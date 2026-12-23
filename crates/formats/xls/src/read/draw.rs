//! Рисунки, фигуры, диаграммы и примечания поверх листа.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS};
use ro_codecs::bytes::Bytes;
use ro_comments::{CommentId, Remark, Signature, Thread};
use ro_figures::{Anchor, Art, Body, Figure, Flow, Frame, Paragraph, Run, Side, Style, TURN};
use ro_ledger::Sheet;
use ro_odraw::{Bounds, Paint, Shape, id, shapes};
use ro_shapes::Color;
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, Corner, FigureId, PictureData, PictureId, Placement,
    SheetComment, SheetFigure, SheetPicture,
};

use super::chart;
use super::globals::Globals;
use super::tree::{Builder, Node};
use crate::lost::{Loss, Lost};
use crate::record::Record;
use crate::text::Spread;
use crate::{ids, text};

const PICTURE: u16 = 0x08;
const NOTE: u16 = 0x19;
/// Кнопки, флажки и списки.
const CONTROLS: [u16; 11] = [
    0x07, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14,
];
/// Часть записи объекта, которую заводят внедрённые программы.
const EMBEDDED: u16 = 0x09;
/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 16;

/// Текст объекта: абзацы и поля задаёт фигура.
#[derive(Debug, Default)]
struct Words {
    flags: u16,
    turn: u16,
    units: Vec<u16>,
    runs: Vec<(usize, u16)>,
}

#[derive(Debug, Default)]
struct Object {
    kind: u16,
    id: u16,
    has_program: bool,
    words: Option<Words>,
    chart: Option<Node>,
}

struct Note {
    cell: Cell,
    object: u16,
    author: String,
}

pub(super) struct Objects<'a> {
    globals: &'a Globals,
    sheet: usize,
    drawing: Vec<u8>,
    list: Vec<Object>,
    notes: Vec<Note>,
    chart: Option<Builder>,
    /// Весь лист — одна диаграмма.
    is_chart: bool,
}

struct Palette<'a>(&'a Globals);

impl Paint for Palette<'_> {
    fn scheme(&self, index: u8) -> Option<[u8; 3]> {
        match index {
            0x40 => Some([0; 3]),
            0x41 | 0x4E => Some([0xFF; 3]),
            0x50 => Some([0xFF, 0xFF, 0xE1]),
            _ => self.0.palette.color(u16::from(index)),
        }
    }

    // Рисунок в заливке фигуры листа модель не хранит.
    fn picture(&self, _: u32) -> Option<String> {
        None
    }
}

impl<'a> Objects<'a> {
    pub fn new(globals: &'a Globals, sheet: usize) -> Self {
        Self {
            globals,
            sheet,
            drawing: Vec::new(),
            list: Vec::new(),
            notes: Vec::new(),
            chart: None,
            is_chart: false,
        }
    }

    /// Лист целиком занят диаграммой.
    pub fn whole_chart(&mut self) {
        self.is_chart = true;
        self.chart = Some(Builder::new());
    }

    /// Возвращает `false`, если запись к объектам не относится.
    pub fn record(&mut self, record: &Record, depth: u32, lost: &mut Lost) -> bool {
        let is_inside = depth > 1;
        match record.id {
            ids::BOF if depth == 2 && !self.is_chart => self.chart = Some(Builder::new()),
            // Лист диаграммы заканчивается вместе с потоком листа.
            ids::EOF if depth == 1 && !self.is_chart => {
                let done = self.chart.take().map(Builder::finish);
                if let Some(object) = self.list.last_mut() {
                    object.chart = done;
                }
            }
            _ if is_inside || self.is_chart => {
                if let Some(builder) = &mut self.chart {
                    builder.push(record);
                }
                // Разметку страницы лист диаграммы хранит как обычный, а его
                // числа — это точки рядов.
                return is_inside
                    || matches!(record.id, ids::NUMBER | ids::LABEL | ids::BLANK | ids::RK);
            }
            ids::DRAWING => self.drawing.extend_from_slice(&record.data),
            ids::OBJ => {
                if let Some(object) = object(record.input()) {
                    self.list.push(object);
                }
                // За объектом в продолжении лежит только рисунок.
                if let Some(start) = record.breaks.first() {
                    self.drawing.extend_from_slice(&record.data[*start..]);
                }
            }
            ids::TEXT_OBJECT => {
                let (text, rest) = parted(record);
                self.drawing.extend_from_slice(rest);
                let words = words(&text);
                match self.list.last_mut() {
                    Some(object) if words.is_some() => object.words = words,
                    _ => lost.add(Loss::Damaged),
                }
            }
            ids::NOTE => match note(record.input()) {
                Some(note) => self.notes.push(note),
                None => lost.add(Loss::Damaged),
            },
            _ => return false,
        }
        true
    }

    pub fn finish(mut self, sheet: &mut Sheet, lost: &mut Lost) {
        if self.is_chart {
            let root = self.chart.take().map(Builder::finish).unwrap_or_default();
            let anchor = ChartAnchor::Sized {
                from: Corner::default(),
                width: 720.0,
                height: 480.0,
            };
            self.put_chart(
                &root,
                String::new(),
                (anchor, Placement::Fixed),
                sheet,
                lost,
            );
            return;
        }
        self.comments(sheet);
        let drawing = std::mem::take(&mut self.drawing);
        let mut objects = std::mem::take(&mut self.list).into_iter();
        for shape in shapes(&drawing) {
            self.top(&shape, &mut objects, sheet, lost);
        }
        // Фигуры без описания рисунка бывают у книг из других программ.
        for object in objects {
            if object.chart.is_none() {
                lost.add(Loss::Figure);
            }
            if let Some(root) = object.chart {
                let anchor = ChartAnchor::Sized {
                    from: Corner::default(),
                    width: 360.0,
                    height: 216.0,
                };
                self.put_chart(&root, String::new(), (anchor, Placement::Move), sheet, lost);
            }
        }
    }

    fn put_chart(
        &self,
        root: &Node,
        name: String,
        (anchor, placement): (ChartAnchor, Placement),
        sheet: &mut Sheet,
        lost: &mut Lost,
    ) {
        let Some(chart) = chart::read(root, self.globals) else {
            return lost.add(Loss::Chart);
        };
        sheet.extras.charts.push(ChartObject {
            id: ChartId::default(),
            name,
            anchor,
            placement,
            chart,
            pivot: None,
            origin: None,
            place: None,
        });
    }

    fn comments(&self, sheet: &mut Sheet) {
        let texts: HashMap<u16, String> = self
            .list
            .iter()
            .filter(|object| object.kind == NOTE)
            .filter_map(|object| {
                let words = object.words.as_ref()?;
                let text = String::from_utf16_lossy(&words.units);
                Some((object.id, text.replace('\r', "\n")))
            })
            .collect();
        for (index, note) in self.notes.iter().enumerate() {
            let Some(text) = texts.get(&note.object) else {
                continue;
            };
            // Номера не должны совпасть с номерами других листов.
            let number = (self.sheet * 65_536 + index + 1) as u32;
            let signature = Signature::new(&note.author, String::new());
            // Пустое примечание Excel не хранит.
            if let Ok(remark) = Remark::new(CommentId(number), &signature, text) {
                sheet.extras.comments.push(SheetComment {
                    cell: note.cell,
                    thread: Thread::new(remark),
                    is_note: true,
                });
            }
        }
    }

    /// Фигура верхнего уровня со своим местом на листе.
    fn top(
        &self,
        shape: &Shape,
        objects: &mut impl Iterator<Item = Object>,
        sheet: &mut Sheet,
        lost: &mut Lost,
    ) {
        let object = match shape.data {
            Some(_) => objects.next().unwrap_or_default(),
            None => Object::default(),
        };
        let place = shape.anchor.and_then(|data| anchor(data, sheet));
        let name = shape.properties.text(id::NAME).unwrap_or_default();
        let description = shape.properties.text(id::DESCRIPTION).unwrap_or_default();
        if shape.is_group() {
            let mut parts = Vec::new();
            let whole = Frame {
                width: 1.0,
                height: 1.0,
                ..Frame::default()
            };
            let size = place.map_or((1.0, 1.0), |(anchor, _)| sheet.size(&anchor));
            let whole = match shape.is_sideways() {
                true => upright(&whole, size),
                false => whole,
            };
            self.group(shape, (whole, size), objects, &mut parts, lost, 0);
            if let Some(place) = place.filter(|_| !parts.is_empty()) {
                put_figure(sheet, Art::Group(parts), (name, description), place);
            }
            return;
        }
        // Подсказки и кнопки фильтров программа рисует сама.
        if object.kind == NOTE || shape.is_hidden() && object.kind == 0x14 {
            return;
        }
        let Some(place) = place else {
            return;
        };
        if let Some(root) = &object.chart {
            return self.put_chart(root, name, place, sheet, lost);
        }
        if CONTROLS.contains(&object.kind) {
            // Стрелка списка есть у каждой проверки и у автофильтра.
            if object.kind != 0x14 {
                lost.add(Loss::Control);
            }
            return;
        }
        if object.has_program {
            lost.add(Loss::Control);
        }
        let number = shape.properties.number(id::PICTURE);
        if object.kind == PICTURE || shape.kind == 75 || number.is_some() {
            let blip = number.and_then(|number| self.globals.store.get(number));
            let Some(blip) = blip else {
                return lost.add(Loss::Picture);
            };
            let number = sheet.extras.pictures.len() + 1;
            let crop = shape.crop();
            let turn = shape.rotation() / 360.0 * TURN as f64;
            sheet.extras.pictures.push(SheetPicture {
                id: PictureId::default(),
                name: match name.is_empty() {
                    true => format!("Picture {number}"),
                    false => name,
                },
                description,
                anchor: place.0,
                placement: place.1,
                crop: [crop.left, crop.top, crop.right, crop.bottom],
                rotation: turn.round() as i64,
                flips: shape.flips(),
                resource: format!("new/{}-{number}.{}", self.sheet + 1, blip.extension),
                data: Some(PictureData(Arc::from(blip.data.as_slice()))),
                origin: None,
            });
            return;
        }
        let size = sheet.size(&place.0);
        let figure = self.figure(shape, object.words.as_ref(), size, lost);
        put_figure(sheet, figure.into(), (name, description), place);
    }

    fn figure(
        &self,
        shape: &Shape,
        words: Option<&Words>,
        size: (f64, f64),
        lost: &mut Lost,
    ) -> Figure {
        if matches!(shape.properties.number(id::FILL_KIND), Some(1..=3)) {
            lost.add(Loss::Fill);
        }
        let mut figure = shape.figure(size, &Palette(self.globals));
        if let Some(words) = words.filter(|_| !figure.is_line) {
            figure.body = Some(self.body(shape, words));
        }
        figure
    }

    fn body(&self, shape: &Shape, words: &Words) -> Body {
        let mut body = shape.body();
        body.anchor = match words.flags >> 4 & 7 {
            2 => Anchor::Middle,
            3 => Anchor::Bottom,
            _ => Anchor::Top,
        };
        body.flow = match words.turn {
            2 => Flow::Up,
            1 | 3 => Flow::Down,
            _ => Flow::Horizontal,
        };
        let side = match words.flags >> 1 & 7 {
            2 => Side::Center,
            3 => Side::End,
            4 | 7 => Side::Justify,
            _ => Side::Start,
        };
        let mut paragraphs = vec![Paragraph::new(side, Vec::new(), self.style(0))];
        let ends = words.runs.iter().skip(1).map(|(at, _)| *at);
        let ends = ends.chain([words.units.len()]);
        let runs: Vec<(usize, u16)> = match words.runs.first() {
            Some((0, _)) => words.runs.clone(),
            _ => vec![(0, 0)],
        };
        for ((from, font), to) in runs.into_iter().zip(ends) {
            let to = to.min(words.units.len());
            let text = String::from_utf16_lossy(&words.units[from.min(to)..to]);
            let style = self.style(font);
            for (index, line) in text.replace('\r', "\n").split('\n').enumerate() {
                if index > 0 {
                    paragraphs.push(Paragraph::new(side, Vec::new(), style.clone()));
                }
                let Some(last) = paragraphs.last_mut() else {
                    continue;
                };
                if !line.is_empty() {
                    last.runs.push(Run {
                        text: line.to_owned(),
                        style: style.clone(),
                    });
                    last.mark = style.clone();
                }
            }
        }
        body.paragraphs = paragraphs;
        body
    }

    fn style(&self, font: u16) -> Style {
        let Some(font) = self.globals.font(font) else {
            return Style::sized(1000);
        };
        Style {
            size: (font.size * 100.0).round() as u32,
            bold: font.bold,
            italic: font.italic,
            underline: font.underline != ro_ledger::Underline::None,
            strike: font.strike,
            color: font.color.map(Color::rgb),
            font: Some(font.name.clone()),
        }
    }

    /// Части группы. Их место записано в координатах группы, `whole` — рамка
    /// группы в долях всего объекта и размер объекта в пунктах.
    fn group(
        &self,
        group: &Shape,
        (whole, size): (Frame, (f64, f64)),
        objects: &mut impl Iterator<Item = Object>,
        parts: &mut Vec<ro_figures::Part>,
        lost: &mut Lost,
        depth: usize,
    ) {
        let space = frame(&group.space.unwrap_or_default());
        let start = parts.len();
        for child in &group.children {
            let object = match child.data {
                Some(_) => objects.next().unwrap_or_default(),
                None => Object::default(),
            };
            let own = child.place.unwrap_or_default();
            let mut place = whole.place(&space, &frame(&own));
            if child.is_sideways() {
                place = upright(&place, size);
            }
            if child.is_group() {
                if depth < MAX_DEPTH {
                    self.group(child, (place, size), objects, parts, lost, depth + 1);
                }
                continue;
            }
            if object.chart.is_some() || child.properties.number(id::PICTURE).is_some() {
                lost.add(Loss::Picture);
                continue;
            }
            let own = (place.width * size.0, place.height * size.1);
            let figure = self.figure(child, object.words.as_ref(), own, lost);
            parts.push(ro_figures::Part {
                frame: place,
                figure,
            });
        }
        let turn = (group.rotation() / 360.0 * TURN as f64).round() as i64;
        let flips = group.flips();
        if turn != 0 || flips != (false, false) {
            for part in &mut parts[start..] {
                part.turn(&whole, turn, flips);
            }
        }
    }
}

fn frame(bounds: &Bounds) -> Frame {
    Frame {
        x: f64::from(bounds.left),
        y: f64::from(bounds.top),
        width: bounds.width(),
        height: bounds.height(),
    }
}

/// Рамка фигуры до поворота: у стоящей на боку записана повёрнутая.
fn upright(place: &Frame, size: (f64, f64)) -> Frame {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return *place;
    }
    let width = place.height * size.1 / size.0;
    let height = place.width * size.0 / size.1;
    Frame {
        x: place.x + (place.width - width) / 2.0,
        y: place.y + (place.height - height) / 2.0,
        width,
        height,
    }
}

fn put_figure(
    sheet: &mut Sheet,
    art: Art,
    (name, description): (String, String),
    (anchor, placement): (ChartAnchor, Placement),
) {
    let number = sheet.extras.figures.len() + 1;
    sheet.extras.figures.push(SheetFigure {
        id: FigureId::default(),
        name: match name.is_empty() {
            true => format!("Shape {number}"),
            false => name,
        },
        description,
        anchor,
        placement,
        art,
        origin: None,
    });
}

/// Место на листе: ячейки под углами и отступы в долях их размеров.
fn anchor(data: &[u8], sheet: &Sheet) -> Option<(ChartAnchor, Placement)> {
    let mut input = Bytes::new(data);
    let flags = input.u16()?;
    let mut corner = || {
        let column = u32::from(input.u16()?).min(MAX_COLUMNS - 1);
        let x = f64::from(input.u16()?.min(1024)) / 1024.0;
        let row = u32::from(input.u16()?).min(MAX_ROWS - 1);
        let y = f64::from(input.u16()?.min(256)) / 256.0;
        Some(Corner {
            cell: Cell::new(row, column),
            x: x * sheet.width(column),
            y: y * sheet.height(row),
        })
    };
    let (from, to) = (corner()?, corner()?);
    let cells = ChartAnchor::Cells { from, to };
    if flags & 3 == 0 {
        return Some((cells, Placement::MoveAndSize));
    }
    let (width, height) = sheet.size(&cells);
    let anchor = ChartAnchor::Sized {
        from,
        width,
        height,
    };
    Some(match flags & 1 {
        0 => (anchor, Placement::Move),
        _ => (anchor, Placement::Fixed),
    })
}

fn object(mut input: Bytes) -> Option<Object> {
    let mut object = Object::default();
    while let Some((kind, size)) = input.u16().zip(input.u16()) {
        // Список записан с неверной длиной, но он всегда последний.
        let Some(mut data) = input.take(usize::from(size)).map(Bytes::new) else {
            break;
        };
        match kind {
            0x15 => (object.kind, object.id) = (data.u16()?, data.u16()?),
            EMBEDDED => object.has_program = true,
            0 => break,
            _ => {}
        }
    }
    Some(object)
}

/// Отделяет от надписи рисунок. Большой рисунок Excel продолжает прямо за её
/// текстом, а своей записи для него не заводит.
fn parted<'r>(record: &'r Record<'_>) -> (Record<'r>, &'r [u8]) {
    let mut input = record.input();
    let mut size = || {
        input.skip(10)?;
        Some((usize::from(input.u16()?), usize::from(input.u16()?)))
    };
    let (mut count, mut runs) = size().unwrap_or_default();
    let mut used = 0;
    for (index, start) in record.breaks.iter().enumerate() {
        let end = record.breaks.get(index + 1);
        let end = end.copied().unwrap_or(record.data.len());
        if count > 0 {
            let width = match record.data.get(*start) {
                Some(flags) if flags & 1 != 0 => 2,
                _ => 1,
            };
            count = count.saturating_sub((end - start).saturating_sub(1) / width);
        } else if runs > 0 {
            runs = runs.saturating_sub(end - start);
        } else {
            break;
        }
        used = index + 1;
    }
    let end = record.breaks.get(used);
    let end = end.copied().unwrap_or(record.data.len());
    let text = Record {
        id: record.id,
        data: Cow::Borrowed(&record.data[..end]),
        breaks: record.breaks[..used].to_vec(),
    };
    (text, &record.data[end..])
}

fn words(record: &Record) -> Option<Words> {
    let mut input = record.input();
    let flags = input.u16()?;
    let turn = input.u16()?;
    input.skip(6)?;
    let count = usize::from(input.u16()?);
    let size = usize::from(input.u16()?);
    let mut words = Words {
        flags,
        turn,
        ..Words::default()
    };
    let Some(start) = record.breaks.first().filter(|_| count > 0) else {
        return Some(words);
    };
    words.units = Spread::new(record, *start).units(count, false)?;
    let runs = record.data.len().checked_sub(size)?;
    let mut input = Bytes::new(&record.data[runs..]);
    while let Some((at, font)) = input.u16().zip(input.u16()) {
        input.skip(4);
        // Последняя запись только отмечает конец текста.
        if usize::from(at) < count {
            words.runs.push((usize::from(at), font));
        }
    }
    Some(words)
}

fn note(mut input: Bytes) -> Option<Note> {
    let cell = super::cells::cell(&mut input)?;
    input.skip(2)?;
    let object = input.u16()?;
    Some(Note {
        cell,
        object,
        author: text::long(&mut input).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_continues_after_the_text() {
        let mut data = vec![0; 18];
        (data[10], data[12]) = (2, 16);
        let mut breaks = vec![18];
        data.extend(b"\0ab");
        breaks.push(data.len());
        data.extend([0; 16]);
        breaks.push(data.len());
        data.extend([7; 5]);
        let record = Record {
            id: ids::TEXT_OBJECT,
            data: Cow::Borrowed(&data),
            breaks,
        };
        let (text, rest) = parted(&record);
        assert_eq!(rest, [7; 5]);
        assert_eq!(words(&text).unwrap().units, [97, 98]);
    }
}
