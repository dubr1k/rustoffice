//! Рисунки, фигуры, диаграммы и примечания поверх листа.

use ro_calc::Cell;
use ro_codecs::bytes::Put;
use ro_comments::Thread;
use ro_figures::{Anchor, Art, BREAK, Body, Figure, Flow, Part, Side};
use ro_ledger::Sheet;
use ro_odraw::write::{Drawn, Ink, container, drawing, figure, group, put, space, turned};
use ro_odraw::{ANCHOR, Bounds, CHILD_ANCHOR, DATA, Records, TEXT, id};
use ro_shapes::{Color, Crop, Rgba, Theme};
use ro_sheets::{ChartAnchor, Corner, Placement, SheetPicture};

use super::loss::Loss;
use super::prepare::{LAST_COLUMN, LAST_ROW};
use super::stream::{Spread, Stream};
use super::{Book, chart, filter, fonts, text};
use crate::ids;

/// Контейнер одной фигуры.
const SHAPE: u16 = 0xF004;
const CHILD: u32 = 0x02;
const HAS_PLACE: u32 = 0x200;
/// Единиц координат группы в пункте.
const UNITS: f64 = 12_700.0;

/// Виды объектов книги.
const GROUP: u16 = 0x00;
const CHART: u16 = 0x05;
const WORDS: u16 = 0x06;
const PICTURE: u16 = 0x08;
const BUTTON: u16 = 0x14;
const NOTE: u16 = 0x19;
const FIGURE: u16 = 0x1E;

/// Закрыт защитой, печатается, заливку и линию выбирает фигура.
const USUAL: u16 = 0x6011;
/// Длина списка кнопки фильтра: такой её всегда записывает Excel.
const LIST_SIZE: u16 = 0x1FEE;
const MAX_TEXT: usize = 32_767;
const MAX_AUTHOR: usize = 54;

struct Paints<'a>(&'a Theme);

impl Ink for Paints<'_> {
    fn color(&self, color: &Color) -> Rgba {
        color.resolve(self.0)
    }

    // У фигур листа рисунков в заливке модель не хранит.
    fn picture(&mut self, _: &str) -> Option<u32> {
        None
    }
}

/// Рисунок листа, который собирается по одной фигуре.
struct Canvas<'a, 'b> {
    book: &'a mut Book<'b>,
    sheet: &'a Sheet,
    /// Номер рисунка в книге, с единицы.
    number: u16,
    /// Сколько объектов листа уже заведено.
    count: u16,
    shapes: Vec<u8>,
    /// Записи книги, которые разрывают рисунок: по порядку фигур.
    tails: Vec<Stream>,
}

pub fn write(index: usize, sheet: &Sheet, book: &mut Book, output: &mut Stream) {
    let extras = &sheet.extras;
    let is_empty = extras.pictures.is_empty()
        && extras.figures.is_empty()
        && extras.charts.is_empty()
        && extras.comments.is_empty()
        && extras.filter.is_none();
    if is_empty {
        return;
    }
    let number = index as u16 + 1;
    let root = book.numbers.next(number);
    let mut canvas = Canvas {
        book,
        sheet,
        number,
        count: 0,
        shapes: Vec::new(),
        tails: Vec::new(),
    };
    for picture in &extras.pictures {
        canvas.picture(picture);
    }
    for own in &extras.figures {
        let Some(place) = canvas.place(&own.anchor, own.placement) else {
            continue;
        };
        let names = (own.name.as_str(), own.description.as_str());
        let size = sheet.size(&own.anchor);
        match &own.art {
            Art::Figure(figure) => canvas.figure(figure, size, names, &place, 0),
            Art::Group(parts) => canvas.group(parts, size, names, &place),
            Art::Diagram(diagram) => {
                canvas.book.losses.add(Loss::Diagram);
                canvas.group(&diagram.parts(size), size, names, &place);
            }
        }
    }
    for own in &extras.charts {
        let Some(place) = canvas.place(&own.anchor, own.placement) else {
            continue;
        };
        let mut drawn = Drawn::host();
        drawn.name(&own.name, "");
        let mut tail = canvas.object(CHART, USUAL, &[]);
        let size = sheet.size(&own.anchor);
        chart::write(&own.chart, size, canvas.book, &mut tail);
        canvas.shape(&drawn, &place, 0, (tail, None));
    }
    let notes = canvas.notes();
    canvas.buttons();
    let Canvas { shapes, tails, .. } = canvas;
    if !tails.is_empty() {
        let whole = drawing(&book.numbers, number, root, &shapes, &[]);
        split(&whole, &tails, output);
    }
    output.bytes.put(&notes.bytes);
}

/// Чередует части рисунка с записями книги: описание объекта идёт сразу за
/// его местом, текст — за отметкой о тексте.
fn split(whole: &[u8], tails: &[Stream], output: &mut Stream) {
    let mut ends = Vec::new();
    cuts(whole, 0, &mut ends);
    let mut from = 0;
    for (end, tail) in ends.into_iter().zip(tails) {
        output.put(ids::DRAWING, &whole[from..end]);
        output.bytes.put(&tail.bytes);
        from = end;
    }
}

/// Концы отметок об объектах и тексте от начала рисунка.
fn cuts(data: &[u8], start: usize, output: &mut Vec<usize>) {
    for record in Records::new(data) {
        let end = record.at + record.data.len();
        if matches!(record.kind, DATA | TEXT) {
            output.push(start + end);
        } else if record.is_container() {
            cuts(record.data, start + record.at, output);
        }
    }
}

fn wrap(kind: u16, data: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    put(&mut output, (0, 0, kind), data);
    output
}

impl Canvas<'_, '_> {
    /// Место на листе. `None` — объект целиком за краем листа.
    fn place(&mut self, anchor: &ChartAnchor, placement: Placement) -> Option<Vec<u8>> {
        let sheet = self.sheet;
        let (from, to) = match anchor {
            ChartAnchor::Cells { from, to } => (*from, *to),
            ChartAnchor::Sized {
                from,
                width,
                height,
            } => {
                let (x, y) = sheet.point(from);
                (*from, sheet.corner(x + width, y + height))
            }
        };
        if from.cell.row > LAST_ROW || from.cell.column > LAST_COLUMN {
            self.book.losses.add(Loss::Clipped);
            return None;
        }
        let mut data = Vec::new();
        data.put_u16(match placement {
            Placement::MoveAndSize => 0,
            Placement::Move => 2,
            Placement::Fixed => 3,
        });
        let share = |own: f64, whole: f64, parts: f64| match whole > 0.0 {
            true => (own / whole * parts).round().clamp(0.0, parts - 1.0) as u16,
            false => 0,
        };
        let mut corner = |own: &Corner| {
            let Cell { row, column } = own.cell;
            let across = share(own.x, sheet.width(column), 1024.0);
            let down = share(own.y, sheet.height(row), 256.0);
            let is_right = column > LAST_COLUMN;
            let is_below = row > LAST_ROW;
            data.put_u16(column.min(LAST_COLUMN) as u16);
            data.put_u16(if is_right { 1023 } else { across });
            data.put_u16(row.min(LAST_ROW) as u16);
            data.put_u16(if is_below { 255 } else { down });
        };
        corner(&from);
        corner(&to);
        Some(wrap(ANCHOR, &data))
    }

    /// Описание объекта: вид, номер и особые части.
    fn object(&mut self, kind: u16, flags: u16, parts: &[u8]) -> Stream {
        self.count = self.count.saturating_add(1);
        let mut data = Vec::new();
        for value in [0x15, 0x12, kind, self.count, flags] {
            data.put_u16(value);
        }
        data.put(&[0; 12]);
        data.put(parts);
        // У списка завершающей части нет.
        if kind != BUTTON {
            data.put_u32(0);
        }
        let mut output = Stream::default();
        output.put(ids::OBJ, &data);
        output
    }

    fn shape(
        &mut self,
        drawn: &Drawn,
        place: &[u8],
        flags: u32,
        (object, words): (Stream, Option<Stream>),
    ) {
        let id = self.book.numbers.next(self.number);
        let mut data = Vec::new();
        drawn.put(id, flags, &mut data);
        data.put(place);
        data.put(&wrap(DATA, &[]));
        self.tails.push(object);
        if let Some(words) = words {
            data.put(&wrap(TEXT, &[]));
            self.tails.push(words);
        }
        self.shapes.put(&container(SHAPE, 0, &data));
    }

    fn picture(&mut self, own: &SheetPicture) {
        let number = own
            .data
            .as_ref()
            .and_then(|data| self.book.blips.add(&data.0));
        let Some(number) = number else {
            return self.book.losses.add(Loss::Picture);
        };
        let Some(place) = self.place(&own.anchor, own.placement) else {
            return;
        };
        let [left, top, right, bottom] = own.crop;
        let crop = Crop {
            left,
            top,
            right,
            bottom,
        };
        let mut drawn = Drawn::picture(number, crop);
        drawn.place(own.rotation, own.flips);
        drawn.name(&own.name, &own.description);
        let mut parts = Vec::new();
        // Вид в буфере обмена и способ вывода.
        for value in [7, 2, 0xFFFF, 8, 2, 1] {
            parts.put_u16(value);
        }
        let object = self.object(PICTURE, USUAL, &parts);
        self.shape(&drawn, &place, 0, (object, None));
    }

    fn figure(
        &mut self,
        own: &Figure,
        size: (f64, f64),
        (name, description): (&str, &str),
        place: &[u8],
        flags: u32,
    ) {
        let theme = self.book.prepared.ledger.scheme.clone();
        let mut drawn = figure(own, size, &mut Paints(&theme));
        drawn.name(name, description);
        if drawn.is_rough {
            self.book.losses.add(Loss::Figure);
        }
        let words = own.body.as_ref().filter(|_| !own.is_line);
        let words = words.map(|body| self.words(body, &theme));
        let kind = if own.is_text_box { WORDS } else { FIGURE };
        let object = self.object(kind, USUAL, &[]);
        self.shape(&drawn, place, flags, (object, words));
    }

    fn group(
        &mut self,
        parts: &[Part],
        (width, height): (f64, f64),
        (name, description): (&str, &str),
        place: &[u8],
    ) {
        let id = self.book.numbers.next(self.number);
        let object = self.object(GROUP, USUAL, &[6, 0, 2, 0, 0, 0]);
        self.tails.push(object);
        let outer = std::mem::take(&mut self.shapes);
        for part in parts {
            let own = &part.frame;
            let side = |share: f64, whole: f64| (share * whole * UNITS).round() as i32;
            let bounds = Bounds {
                left: side(own.x, width),
                top: side(own.y, height),
                right: side(own.x + own.width, width),
                bottom: side(own.y + own.height, height),
            };
            let bounds = turned(&bounds, part.figure.is_sideways());
            let place = space(CHILD_ANCHOR, 0, &bounds);
            let size = (own.width * width, own.height * height);
            self.figure(&part.figure, size, ("", ""), &place, CHILD);
        }
        let children = std::mem::replace(&mut self.shapes, outer);
        let whole = Bounds {
            left: 0,
            top: 0,
            right: (width * UNITS).round() as i32,
            bottom: (height * UNITS).round() as i32,
        };
        let mut names = Drawn::default();
        names.name(name, description);
        let mut head = Vec::new();
        if !names.table.is_empty() {
            names.table.put(&mut head);
        }
        head.put(place);
        head.put(&wrap(DATA, &[]));
        self.shapes
            .put(&group(id, HAS_PLACE, &whole, &head, &children));
    }

    /// Текст фигуры. Направление, место и сторона общие для всех абзацев.
    fn words(&mut self, body: &Body, theme: &Theme) -> Stream {
        let usual = self.book.usual_font();
        let mut units = Vec::new();
        let mut runs = Vec::new();
        for (index, paragraph) in body.paragraphs.iter().enumerate() {
            if index > 0 {
                units.push(u16::from(b'\n'));
            }
            for run in &paragraph.runs {
                let font = fonts::of_style(&run.style, theme, &usual);
                let font = self.book.fonts.index(&font).unwrap_or_else(|| {
                    self.book.losses.add(Loss::Look);
                    0
                });
                if runs.last().is_none_or(|(_, last)| *last != font) {
                    runs.push((units.len(), font));
                }
                let text = run.text.replace(BREAK, "\n");
                units.extend(text.encode_utf16());
            }
        }
        let side = body.paragraphs.first().map_or(Side::Start, |own| own.side);
        let side = match side {
            Side::Start => 1,
            Side::Center => 2,
            Side::End => 3,
            Side::Justify => 4,
        };
        let down = match body.anchor {
            Anchor::Top => 1,
            Anchor::Middle => 2,
            Anchor::Bottom => 3,
        };
        let turn = match body.flow {
            Flow::Horizontal => 0,
            Flow::Up => 2,
            Flow::Down => 3,
        };
        words((side << 1 | down << 4, turn), units, runs)
    }

    /// Скрытые рамки примечаний. Сами записи о них идут после рисунка.
    fn notes(&mut self) -> Stream {
        let mut output = Stream::default();
        for own in &self.sheet.extras.comments {
            let Cell { row, column } = own.cell;
            if row > LAST_ROW || column > LAST_COLUMN {
                self.book.losses.add(Loss::Clipped);
                continue;
            }
            if !own.is_note || !own.thread.replies.is_empty() {
                self.book.losses.add(Loss::Comment);
            }
            // Рамка справа от ячейки, а у края листа — слева.
            let left = if column + 3 > LAST_COLUMN {
                column.saturating_sub(3)
            } else {
                column + 1
            };
            let top = row.saturating_sub(1).min(LAST_ROW - 4);
            let mut place = 0_u16.to_le_bytes().to_vec();
            for value in [left, 240, top, 26, left + 2, 240, top + 4, 26] {
                place.put_u16(value as u16);
            }
            let mut drawn = Drawn {
                kind: 202,
                flags: 0xA00,
                ..Drawn::default()
            };
            // Бледный фон подсказки из цветов системы.
            for (id, value) in [
                (id::TEXT_FLAGS, 0x0008_0008),
                (id::FILL_COLOR, 0x0800_0050),
                (id::FILL_BACK, 0x0800_0050),
                (id::FILL_FLAGS, 0x0010_0010),
                (id::SHADOW_FLAGS, 0x0003_0003),
            ] {
                drawn.table.set(id, value);
            }
            drawn.table.flag(id::GROUP_FLAGS, 1, true);
            let mut parts = Vec::new();
            for value in [0x0D, 0x16] {
                parts.put_u16(value);
            }
            parts.put(&[0; 22]);
            let object = self.object(NOTE, 0x4011, &parts);
            let units = text::units(&spoken(&own.thread), MAX_TEXT);
            let words = words((1 << 1 | 1 << 4, 0), units, vec![(0, 0)]);
            self.shape(&drawn, &wrap(ANCHOR, &place), 0, (object, Some(words)));
            let mut data = Vec::new();
            data.put_u16(row as u16);
            data.put_u16(column as u16);
            data.put_u16(0);
            data.put_u16(self.count);
            text::long(&own.thread.remark.signature.author, MAX_AUTHOR, &mut data);
            data.put_u8(0);
            output.put(ids::NOTE, &data);
        }
        output
    }

    /// Кнопки автофильтра в его первой строке.
    fn buttons(&mut self) {
        let filter = self.sheet.extras.filter.as_ref();
        let Some(range) = filter.and_then(filter::range) else {
            return;
        };
        let row = range.start.row;
        for column in range.start.column..=range.end.column {
            let mut place = 1_u16.to_le_bytes().to_vec();
            for value in [column, 0, row, 0, column + 1, 0, row + 1, 0] {
                place.put_u16(value as u16);
            }
            let mut drawn = Drawn {
                kind: 201,
                flags: 0xA00,
                ..Drawn::default()
            };
            for (id, value) in [
                (127, 0x0104_0104),
                (id::TEXT_FLAGS, 0x0008_0008),
                (id::FILL_FLAGS, 0x0001_0000),
                (id::LINE_FLAGS, 0x0008_0000),
                (id::GROUP_FLAGS, 0x0002_0000),
            ] {
                drawn.table.set(id, value);
            }
            let mut parts = Vec::new();
            // Полоса прокрутки списка, затем сам список, пока пустой.
            for value in [0x0C, 0x14, 0, 0, 0, 0, 100, 1, 10, 0, 16, 1] {
                parts.put_u16(value);
            }
            for value in [0x13, LIST_SIZE, 0, 0, 0, 0x0301, 0, 2, 8, 0] {
                parts.put_u16(value);
            }
            parts.put(&[0; 4]);
            let object = self.object(BUTTON, 0x2101, &parts);
            self.shape(&drawn, &wrap(ANCHOR, &place), 0, (object, None));
        }
    }
}

/// Примечание одним текстом: у обсуждения перед словами стоит автор.
fn spoken(thread: &Thread) -> String {
    if thread.replies.is_empty() {
        return thread.remark.text.clone();
    }
    let all = thread
        .remarks()
        .map(|own| format!("{}: {}", own.signature.author, own.text));
    all.collect::<Vec<_>>().join("\n")
}

/// Запись о тексте, сам текст и смены шрифта в нём.
fn words((flags, turn): (u16, u16), mut units: Vec<u16>, mut runs: Vec<(usize, u16)>) -> Stream {
    units.truncate(MAX_TEXT);
    runs.retain(|(at, _)| *at < units.len());
    if runs.first().is_none_or(|(at, _)| *at != 0) {
        runs.insert(0, (0, 0));
    }
    runs.push((units.len(), 0));
    let has_text = !units.is_empty();
    let mut head = Vec::new();
    head.put_u16(flags | 0x200);
    head.put_u16(turn);
    head.put(&[0; 6]);
    head.put_u16(units.len() as u16);
    head.put_u16(if has_text { runs.len() as u16 * 8 } else { 0 });
    head.put_u32(0);
    let mut parts = vec![head];
    if has_text {
        let is_wide = text::is_wide(&units);
        let mut spread = Spread::new(vec![u8::from(is_wide)]);
        spread.units(&units, is_wide);
        parts.extend(spread.parts);
        let mut data = Vec::new();
        for (at, font) in runs {
            data.put_u16(at as u16);
            data.put_u16(font);
            data.put_u32(0);
        }
        parts.extend(data.chunks(super::stream::LIMIT).map(<[u8]>::to_vec));
    }
    let mut output = Stream::default();
    output.parts(ids::TEXT_OBJECT, &parts);
    output
}
