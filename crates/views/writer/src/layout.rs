//! Вёрстка документа на страницах. Координаты отсчитываются от угла страницы
//! в точках экрана при текущем масштабе.

mod count;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::cuts::Cut;
use crate::folio::{self, Folio};
use crate::footnotes::{self, Footnote, Shelves};
use crate::paper::Paper;
use egui::{Align, Galley, Rect, vec2};
use ro_pages::{Block, Pages};
use ro_writer::{
    NoteKind, ObjectKind, Paragraph, ParagraphEdges, ParagraphId, Place, SectionStart,
};

use crate::shape::{Shaper, twips};
use crate::tabs::Fill;
use crate::wrapping::{self, Exclusion};

/// Строки абзаца, которые попали на одну страницу.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    pub shift: f32,
    pub page: usize,
    pub y: f32,
    pub height: f32,
    /// Верх первой из строк внутри вёрстки абзаца.
    pub from: f32,
    pub rows: Range<usize>,
    /// Повтор заголовка таблицы: курсор сюда не ставится.
    pub is_copy: bool,
}

pub(crate) struct Placed {
    /// Номер абзаца документа. `None` — текст сноски.
    pub paragraph: Option<usize>,
    pub galley: Arc<Galley>,
    /// Номера символов, вместо которых рисуются объекты.
    pub objects: Vec<usize>,
    /// Знаки табуляции, место которых заполнено.
    pub fills: Vec<Fill>,
    pub picture: Option<Rect>,
    /// Занятая часть абзаца, включая продолжение рисунка из предыдущего.
    pub exclusion: Option<Exclusion>,
    /// Левый край колонки текста.
    pub x: f32,
    /// Отступ начала строк от края колонки.
    pub start: f32,
    pub width: f32,
    pub pieces: Vec<Piece>,
    pub cell: Option<usize>,
    /// Части абзаца, который обтекает рисунок или переходит в колонку другой
    /// ширины. Пусто — весь абзац свёрстан одним заданием.
    pub cuts: Vec<Cut>,
}

impl Placed {
    /// Точка, от которой вёрстка отсчитывает координаты строк.
    pub fn anchor(&self) -> f32 {
        self.x
            + match self.galley.job.halign {
                Align::Min => 0.0,
                Align::Center => self.width / 2.0,
                Align::Max => self.width,
            }
    }

    pub fn piece_of(&self, row: usize) -> Option<&Piece> {
        let found = self.pieces.iter().find(|piece| piece.rows.contains(&row));
        found.or(self.pieces.last())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cell {
    /// Линии сверху, слева, снизу и справа.
    pub edges: [Option<ro_writer::BorderStyle>; 4],
    pub fill: Option<[u8; 3]>,
    pub page: usize,
    pub rect: Rect,
    /// Повтор ячейки заголовка с этим номером.
    pub copied: Option<usize>,
}

#[derive(Default)]
pub(crate) struct Layout {
    pub pages: Vec<Paper>,
    pub bands: Vec<crate::columns::Band>,
    /// Номера и разделы листов из `pages`.
    pub folios: Vec<Folio>,
    pub placed: Vec<Placed>,
    pub cells: Vec<Cell>,
    pub shelves: Shelves,
    pub note_lines: HashMap<(NoteKind, String), footnotes::NoteLines>,
    /// Место в placed и результат вёрстки. Порядок идентификаторов не обязан
    /// совпадать с порядком абзацев после вставки или перемещения.
    cache: HashMap<ParagraphId, (usize, Cached)>,
    epoch: Option<Epoch>,
    /// Высоты колонтитулов, посчитанные с этими условиями.
    heights: crate::heads::Heights,
    /// Стили, с которыми свёрстаны абзацы из запаса.
    styles: Vec<ro_writer::Style>,
}

/// Условия, при которых прежние размеры строк верны.
#[derive(Clone, Copy, PartialEq)]
struct Epoch {
    scale: f32,
    fonts: u64,
    pixels: f32,
    tab_step: Option<i32>,
}

struct Cached {
    exclusion: Option<Exclusion>,
    paragraph: Paragraph,
    /// Номера сносок зависят от предыдущих абзацев.
    marks: Vec<String>,
    width: f32,
    galley: Arc<Galley>,
    objects: Vec<usize>,
    fills: Vec<Fill>,
    cuts: Vec<Cut>,
}

pub(crate) enum Owner {
    /// Номер в `placed` и первая строка блока.
    Text(usize, usize),
    /// Строка таблицы и заголовок, который повторяется над ней.
    Row(crate::table::Line, Option<Arc<crate::table::Heading>>),
}

impl Layout {
    pub fn update(&mut self, shaper: &mut Shaper<'_>) {
        let epoch = Epoch {
            scale: shaper.scale,
            fonts: shaper.fonts.generation(),
            pixels: shaper.ctx.pixels_per_point(),
            tab_step: shaper.document.tab_step,
        };
        let styles = &shaper.document.styles;
        if self.epoch != Some(epoch) || self.styles != *styles {
            self.cache.clear();
            self.heights.clear();
            self.epoch = Some(epoch);
            self.styles.clone_from(styles);
        }
        self.placed.clear();
        self.cells.clear();
        self.pages.clear();
        self.bands.clear();
        self.folios.clear();
        self.shelves.clear();
        self.note_lines.clear();
        let mut flow = Flow {
            layout: self,
            footnotes: Vec::new(),
            note_room: (0.0, 0.0),
            has_loose_notes: false,
            blocks: Vec::new(),
            owners: Vec::new(),
            seen: HashMap::new(),
        };
        let doc = shaper.document;
        let mut start = 0;
        for (index, p) in doc.paragraphs().iter().enumerate() {
            if p.section.is_some() && p.place == Place::Body {
                flow.section(shaper, start..index + 1, Some(p.id));
                start = index + 1;
            }
        }
        flow.section(shaper, start..doc.paragraphs().len(), None);
        self.cache = flow.seen;
        self.settle_notes(shaper.scale);
    }

    /// Возвращает лист, на котором раздел начался.
    pub fn place(
        &mut self,
        blocks: &[Block],
        owners: &[Owner],
        paper: Paper,
        continuous: bool,
    ) -> usize {
        // Каждый явный разрыв начинает физическую страницу. Автоматический
        // перенос заполняет сначала оставшиеся колонки.
        if blocks.is_empty() {
            return self.columns(blocks, paper, continuous, false).0;
        }
        let mut start = 0;
        let mut first = None;
        for end in (1..=blocks.len()).filter(|&n| n == blocks.len() || blocks[n].breaks_before) {
            let (base, pages) = self.columns(
                &blocks[start..end],
                paper,
                continuous && start == 0,
                end == blocks.len(),
            );
            first.get_or_insert(base);
            self.assign(owners, paper, (base, start), pages);
            start = end;
        }
        first.unwrap_or(0)
    }
}

impl Layout {
    /// Раздаёт места строкам и ячейкам. `from` — первый лист и первый блок.
    pub fn assign(&mut self, owners: &[Owner], paper: Paper, from: (usize, usize), pages: Pages) {
        let (base, start) = from;
        for mut part in pages.parts {
            part.block += start;
            let shift = paper.shift(part.page);
            part.page = base + part.page / paper.columns;
            match &owners[part.block] {
                Owner::Text(index, first) => {
                    let placed = &mut self.placed[*index];
                    let rows = first + part.rows.start..first + part.rows.end;
                    let from = row_top(&placed.galley, rows.start);
                    placed.pieces.push(Piece {
                        shift,
                        page: part.page,
                        y: part.y,
                        height: row_top(&placed.galley, rows.end) - from,
                        from,
                        rows,
                        is_copy: false,
                    });
                }
                Owner::Row(line, heading) => {
                    if let Some(heading) = heading.as_ref().filter(|_| part.has_heading) {
                        self.repeat(heading, part.page, vec2(shift, part.y - heading.height));
                    }
                    for cell in &line.cells {
                        let cell = &mut self.cells[*cell];
                        cell.page = part.page;
                        cell.rect = cell.rect.translate(vec2(shift, part.y));
                    }
                    for text in &line.texts {
                        for piece in &mut self.placed[*text].pieces {
                            piece.page = part.page;
                            piece.shift = shift;
                            piece.y += part.y;
                        }
                    }
                }
            }
        }
    }

    /// Повторяет заголовок таблицы на новой странице.
    fn repeat(&mut self, heading: &crate::table::Heading, page: usize, at: egui::Vec2) {
        self.cells.extend(heading.cells.iter().map(|cell| Cell {
            page,
            rect: cell.rect.translate(at),
            ..*cell
        }));
        for (text, piece) in &heading.pieces {
            self.placed[*text].pieces.push(Piece {
                page,
                shift: at.x,
                y: piece.y + at.y,
                ..piece.clone()
            });
        }
    }
}

/// Верх строки. Номер за последней строкой означает нижний край абзаца.
pub(crate) fn row_top(galley: &Galley, row: usize) -> f32 {
    match galley.rows.get(row) {
        Some(row) => row.rect().top(),
        None => galley.rect.bottom(),
    }
}

pub(crate) fn row_heights(galley: &Galley) -> Vec<f32> {
    let count = galley.rows.len();
    let tops = (0..=count).map(|row| row_top(galley, row));
    let tops: Vec<f32> = tops.collect();
    tops.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

/// Интервалы до и после абзаца. Между соседями одного стиля их может не быть.
pub(crate) fn gaps(shaper: &Shaper<'_>, index: usize, previous: f32) -> (f32, f32) {
    let (before, after) = paragraph_gaps(shaper.document, index);
    let mut before = twips(before, shaper.scale);
    // Предыдущий абзац уже занял место для своего интервала.
    if !shaper.document.adds_paragraph_spacing {
        before = (before - previous).max(0.0);
    }
    (before, twips(after, shaper.scale))
}

fn paragraph_gaps(document: &ro_writer::Document, index: usize) -> (i32, i32) {
    // В Word для Mac 16.118.1 обычный автоматический интервал равен 14 пт.
    const AUTO: i32 = 280;
    let paragraphs = document.paragraphs();
    let own = &paragraphs[index];
    let format = document.paragraph_format(own);
    let space = |value: Option<i32>, auto: Option<bool>, neighbor: Option<usize>, fallback: i32| {
        let other = neighbor
            .and_then(|n| paragraphs.get(n))
            .filter(|other| other.place == own.place);
        if format.contextual == Some(true) && other.is_some_and(|p| p.style == own.style) {
            return 0;
        }
        if document.adds_paragraph_spacing || auto != Some(true) {
            return value.unwrap_or(fallback).max(0);
        }
        // Снаружи ячейки остаются её собственные поля. Внутри одного
        // списка убираем только автоматическую сторону промежутка.
        if (other.is_none() && matches!(own.place, Place::Cell { .. }))
            || own
                .list
                .as_ref()
                .zip(other.and_then(|p| p.list.as_ref()))
                .is_some_and(|(a, b)| a.list == b.list)
        {
            0
        } else {
            AUTO
        }
    };
    // При doNotUseHTMLParagraphAutoSpacing Word берёт числовые значения
    // даже при «авто». Без заданного значения после абзаца остаются 8 пт.
    let default_after = if document.adds_paragraph_spacing {
        160
    } else {
        0
    };
    (
        space(
            format.space_before,
            format.auto_before,
            index.checked_sub(1),
            0,
        ),
        space(
            format.space_after,
            format.auto_after,
            Some(index + 1),
            default_after,
        ),
    )
}

/// Заливка и линии абзаца. Одинаковая рамка соседей рисуется общей.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Surround {
    pub fill: Option<[u8; 3]>,
    pub edges: ParagraphEdges,
    indents: [Option<i32>; 2],
    place: Place,
}

pub(crate) fn surround(document: &ro_writer::Document, index: usize) -> Option<Surround> {
    let paragraph = document.paragraphs().get(index)?;
    let format = document.paragraph_format(paragraph);
    let fill = format.fill.and_then(ro_writer::Fill::color);
    let edges = format.edges.unwrap_or_default();
    let is_seen = fill.is_some() || edges != ParagraphEdges::default();
    is_seen.then_some(Surround {
        fill,
        edges,
        indents: [format.indent_start, format.indent_end],
        place: paragraph.place,
    })
}

/// Место для верхней и нижней линий рамки вместе с её полями.
fn box_room(shaper: &Shaper<'_>, index: usize) -> (f32, f32) {
    let Some(own) = surround(shaper.document, index) else {
        return (0.0, 0.0);
    };
    let room = |side: usize, neighbour: Option<usize>| {
        let is_joined = neighbour.and_then(|at| surround(shaper.document, at)) == Some(own);
        let line = own.edges.0[side].filter(|_| !is_joined);
        line.map_or(0.0, |(style, space)| {
            let width = i32::from(style.eighths) * 20 / 8;
            twips(i32::from(space) * 20 + width, shaper.scale)
        })
    };
    (room(0, index.checked_sub(1)), room(2, Some(index + 1)))
}

/// Начало строк абзаца от края колонки и их ширина.
pub(crate) fn room(shaper: &Shaper<'_>, paragraph: &Paragraph, width: f32) -> (f32, f32) {
    let format = shaper.document.paragraph_format(paragraph);
    let start = twips(format.indent_start.unwrap_or(0), shaper.scale);
    // Отступ больше колонки оставляет место хотя бы для слова.
    let start = start.min(width * 0.8);
    let end = twips(format.indent_end.unwrap_or(0), shaper.scale);
    // Выступ смещает начало первой строки. Следующие вернутся к отступу
    // через wrap_indent. У списка выступ отведён под номер.
    let hanging = match paragraph.list {
        None => twips(format.indent_first.unwrap_or(0).min(0), shaper.scale),
        Some(_) => 0.0,
    };
    let start = start + hanging;
    (start, (width - start - end).max(8.0))
}

/// Блоки документа по порядку, ещё без страниц.
pub(crate) struct Flow<'a> {
    pub layout: &'a mut Layout,
    pub blocks: Vec<Block>,
    pub owners: Vec<Owner>,
    /// Сноски раздела, для которых ещё нет листа.
    pub footnotes: Vec<Footnote>,
    /// Левый край и ширина сносок раздела.
    pub note_room: (f32, f32),
    /// Сноски идут после текста раздела, а не внизу листов.
    pub has_loose_notes: bool,
    seen: HashMap<ParagraphId, (usize, Cached)>,
}

impl Flow<'_> {
    fn section(&mut self, shaper: &mut Shaper<'_>, range: Range<usize>, end: Option<ParagraphId>) {
        let section = &crate::heads::fitted(shaper, &mut self.layout.heights, end);
        let paper = Paper::new(section, shaper.scale);
        let width = paper.width(0);
        let document = shaper.document;
        let paragraphs = document.paragraphs();
        let left = paper.sheet.left;
        self.note_room = (left, width);
        self.has_loose_notes = paper.is_uneven();
        let mut index = range.start;
        while index < range.end {
            let paragraph = &paragraphs[index];
            match paragraph.place {
                Place::Body => {
                    self.body(shaper, index, left, width);
                    index += 1;
                }
                Place::Cell { table, .. } => {
                    let table = document.outer_table(table);
                    let is_same = |paragraph: &&Paragraph| {
                        matches!(paragraph.place, Place::Cell { table: other, .. }
                            if other == table || document.outer_table(other) == table)
                    };
                    let count = paragraphs[index..].iter().take_while(is_same).count();
                    self.table(shaper, table, index..index + count, left, width);
                    index += count;
                }
            }
        }
        if self.has_loose_notes {
            self.trail_notes(shaper.scale);
        }
        if end.is_none() {
            self.notes(shaper, left, width);
        }
        let continuous = section.start == SectionStart::Continuous;
        let first = match paper.is_uneven() {
            true => self.uneven(shaper, paper, continuous),
            false => self
                .layout
                .place(&self.blocks, &self.owners, paper, continuous),
        };
        let notes = std::mem::take(&mut self.footnotes);
        let layout = &mut *self.layout;
        layout.shelve(notes, shaper.scale);
        let count = layout.pages.len();
        folio::extend(&mut layout.folios, end, section, first, count);
        self.blocks.clear();
        self.owners.clear();
    }

    /// Вёрстка абзаца из запаса или заново. Возвращает номер в `placed`.
    pub fn text(&mut self, shaper: &mut Shaper<'_>, index: usize, x: f32, width: f32) -> usize {
        self.text_with_wrap(shaper, index, x, width, None)
    }

    fn text_with_wrap(
        &mut self,
        shaper: &mut Shaper<'_>,
        index: usize,
        x: f32,
        width: f32,
        continuation: Option<Exclusion>,
    ) -> usize {
        let paragraph = &shaper.document.paragraphs()[index];
        let column = width;
        let (start, width) = room(shaper, paragraph, width);
        let own = wrapping::exclusion(paragraph, width, shaper.scale);
        let picture = own.map(|own| wrapping::picture(own, start, column, shaper.scale));
        let exclusion = own.or(continuation);
        let marks = shaper.document.mark_labels(paragraph);
        let known = self
            .layout
            .cache
            .remove(&paragraph.id)
            .map(|(_, cached)| cached);
        let known = known.filter(|known| {
            known.exclusion == exclusion
                && known.width == width
                && known.marks == marks
                && known.paragraph == *paragraph
        });
        let cached = known.unwrap_or_else(|| {
            let shaped = shaper.paragraph(paragraph, width);
            let job = Arc::new(shaped.job);
            let mut fills = shaped.fills;
            let (cuts, galley) = match exclusion {
                None => (Vec::new(), wrapping::shape(shaper.ctx, (*job).clone())),
                Some(exclusion) => {
                    let narrow = shaper.beside(paragraph, width, exclusion.inset);
                    let (cuts, galley) = wrapping::split(shaper.ctx, &job, narrow.job, exclusion);
                    let end = cuts.first().map_or(0, |cut| cut.symbols.end);
                    let beside = narrow.fills.into_iter().filter(|fill| fill.symbol < end);
                    let below = fills.into_iter().filter(|fill| fill.symbol >= end);
                    fills = beside.chain(below).collect();
                    (cuts, galley)
                }
            };
            Cached {
                exclusion,
                paragraph: paragraph.clone(),
                marks,
                width,
                galley,
                objects: shaped.objects,
                fills,
                cuts,
            }
        });
        self.layout.placed.push(Placed {
            paragraph: Some(index),
            galley: Arc::clone(&cached.galley),
            objects: cached.objects.clone(),
            fills: cached.fills.clone(),
            picture,
            exclusion,
            x: x + start,
            start,
            width,
            pieces: Vec::new(),
            cell: None,
            cuts: cached.cuts.clone(),
        });
        let placed = self.layout.placed.len() - 1;
        self.seen.insert(paragraph.id, (placed, cached));
        self.collect_notes(shaper, index, placed);
        placed
    }

    pub fn body(&mut self, shaper: &mut Shaper<'_>, index: usize, x: f32, width: f32) {
        let paragraph = &shaper.document.paragraphs()[index];
        let format = shaper.document.paragraph_format(paragraph);
        let scale = shaper.scale;
        let mut breaks_before =
            format.page_break_before == Some(true) || self.ends_with_break(shaper, index);
        // Предыдущий блок уже занял свой интервал после абзаца.
        let previous = self
            .blocks
            .last()
            .filter(|_| !breaks_before)
            .map_or(0.0, |block| block.after);
        let (mut before, after) = gaps(shaper, index, previous);
        // Word не добавляет автоматический отступ на первой странице
        // и после принудительного разрыва. Явное число остаётся в силе.
        if (index == 0 || breaks_before)
            && format.auto_before == Some(true)
            && !shaper.document.adds_paragraph_spacing
        {
            before = 0.0;
        }
        let continuation = match !breaks_before && wrapping::can_continue(paragraph) {
            true => {
                let (_, inner) = room(shaper, paragraph, width);
                self.continue_wrap((inner, scale), previous + before)
            }
            false => None,
        };
        let placed = self.text_with_wrap(shaper, index, x, width, continuation);
        let galley = Arc::clone(&self.layout.placed[placed].galley);
        let mut heights = row_heights(&galley);
        // Рамка стоит между текстом и интервалами абзаца.
        let (above, below) = box_room(shaper, index);
        if let Some(last) = heights.last_mut() {
            *last += below;
        }
        let mut start = 0;
        let mut ends = page_breaks(paragraph, &galley);
        let exclusion = self.layout.placed[placed].exclusion;
        // Пока нет следующего обычного абзаца, резервируем место до низа
        // рисунка. Таблица, сноска или новый раздел начнутся ниже него.
        if let (Some(own), Some(last)) = (exclusion, heights.last_mut()) {
            *last += (own.bottom - galley.rect.bottom()).max(0.);
        }
        if let Some(own) = exclusion
            && format.keep_lines != Some(true)
        {
            let rows = galley
                .rows
                .iter()
                .take_while(|r| r.rect().top() < own.bottom)
                .count();
            if rows > 0 && rows < heights.len() {
                ends.push(rows);
            }
        }
        for (number, end) in ends.iter().chain([&heights.len()]).enumerate() {
            if *end <= start {
                continue;
            }
            self.blocks.push(Block {
                rows: heights[start..*end].to_vec(),
                before: if number == 0 { before + above } else { 0.0 },
                after: if *end == heights.len() { after } else { 0.0 },
                breaks_before,
                keeps_with_next: (exclusion.is_none() || *end == heights.len())
                    && format.keep_with_next == Some(true),
                is_solid: format.keep_lines == Some(true) || (start == 0 && exclusion.is_some()),
                heading: 0.0,
                notes: self.note_heights(placed, start..*end),
                allow_widows: format.widow_control == Some(false),
            });
            self.owners.push(Owner::Text(placed, start));
            breaks_before = exclusion.is_none();
            start = *end;
        }
    }

    /// Остаток рисунка рядом со следующим абзацем. `room` — ширина его строк и
    /// масштаб, `gap` — расстояние между абзацами.
    fn continue_wrap(&mut self, room: (f32, f32), gap: f32) -> Option<Exclusion> {
        let Owner::Text(index, _) = self.owners.last()? else {
            return None;
        };
        let prev = &self.layout.placed[*index];
        let own = prev.exclusion?;
        let remaining = own.bottom - prev.galley.rect.bottom();
        if remaining <= 0. || !own.has_room(room.0, room.1) {
            return None;
        }
        let block = self.blocks.last_mut()?;
        let last = block.rows.last_mut()?;
        *last = (*last - remaining).max(0.);
        if remaining <= gap {
            return None;
        }
        // Связываем короткие абзацы до конца рисунка при разбиении на страницы.
        block.keeps_with_next = true;
        Some(Exclusion {
            bottom: remaining - gap,
            ..own
        })
    }

    /// Предыдущий абзац закончился разрывом страницы.
    fn ends_with_break(&self, shaper: &Shaper<'_>, index: usize) -> bool {
        let Some(previous) = index.checked_sub(1) else {
            return false;
        };
        let previous = &shaper.document.paragraphs()[previous];
        let last = previous.content.objects().last();
        previous.text().ends_with(ro_writer::OBJECT)
            && last.is_some_and(|object| object.kind == ObjectKind::PageBreak)
    }

    /// Концевые сноски выводятся после текста документа.
    fn notes(&mut self, shaper: &mut Shaper<'_>, x: f32, width: f32) {
        // Тексты без знаков в документе могут остаться после чужих правок.
        let notes = shaper.document.numbered_notes();
        let notes = notes.filter(|note| note.kind == NoteKind::Endnote);
        for (index, note) in notes.enumerate() {
            let galley = footnotes::galley(shaper, note, width);
            if let Some(known) = self
                .layout
                .note_lines
                .get_mut(&(note.kind, note.id.clone()))
            {
                known.lines = galley.rows.len();
            }
            self.push_note(galley, (x, width), index == 0, shaper.scale);
        }
    }
}

/// Строки, перед которыми внутри абзаца стоит разрыв страницы.
fn page_breaks(paragraph: &Paragraph, galley: &Galley) -> Vec<usize> {
    let mut objects = paragraph.content.objects().iter();
    let mut output = Vec::new();
    for (index, (offset, symbol)) in paragraph.text().char_indices().enumerate() {
        if symbol != ro_writer::OBJECT {
            continue;
        }
        let is_break = objects
            .next()
            .is_some_and(|object| object.kind == ObjectKind::PageBreak);
        // Разрыв в конце абзаца переносит следующий абзац, а не пустую строку.
        if is_break && offset + symbol.len_utf8() < paragraph.len() {
            output.push(ro_view_kit::caret::row_of(galley, index + 1));
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_writer::{Document, LineSpacing};

    #[test]
    fn contextual_spacing_joins_paragraphs_of_one_style() {
        let paragraphs = (0..3).map(|id| {
            let mut own = Paragraph::new(ParagraphId(id), "Строка");
            own.format.space_before = Some(200);
            own.format.space_after = Some(200);
            own.format.contextual = Some(true);
            own.style = (id == 2).then(|| "Heading1".to_owned());
            own
        });
        let document = Document::from_paragraphs(paragraphs.collect());
        let mut stage = ro_stage::Stage::new(800.0, 800.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &document,
                scale: 1.0,
            })
        });
        let pieces: Vec<_> = layout.placed.iter().map(|own| &own.pieces[0]).collect();
        let gap = |index: usize| pieces[index + 1].y - pieces[index].y - pieces[index].height;
        assert!(gap(0).abs() < 0.1, "{}", gap(0));
        assert!(gap(1) > 9.0, "{}", gap(1));
    }

    #[test]
    fn left_tabs_skip_stops_behind_text_and_keep_caret_offsets() {
        let mut p = Paragraph::new(ParagraphId(1), "Старт\tБ\tВ");
        p.format.tabs = [20, 1440, 2880].map(ro_writer::TabStop::left).into();
        let document = Document::from_paragraphs(vec![p]);
        let mut stage = ro_stage::Stage::new(800.0, 800.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        for scale in [1., 1.5] {
            let mut layout = Layout::default();
            stage.frame(vec![], |ui| {
                layout.update(&mut Shaper {
                    ctx: ui.ctx(),
                    fonts: &mut kit.fonts,
                    document: &document,
                    scale,
                })
            });
            let row = &layout.placed[0].galley.rows[0];
            assert_eq!(row.glyphs.len(), 9);
            for (index, stop) in [(6, 72.), (8, 144.)] {
                let x = row.glyphs[index].pos.x;
                assert!((x - stop * scale).abs() <= 1.5, "{x}");
            }
        }
    }

    #[test]
    fn only_referenced_notes_appear_under_the_text() {
        use ro_writer::{InlineObject, Note, NoteKind};
        let mut p = Paragraph::new(ParagraphId(1), "Итог");
        let mark = InlineObject::new(ObjectKind::Footnote, "7");
        p.content.push_object(mark, Default::default());
        let mut document = Document::from_paragraphs(vec![p]);
        for (kind, id) in [
            (NoteKind::Endnote, "7"),
            (NoteKind::Footnote, "2"),
            (NoteKind::Footnote, "7"),
        ] {
            document.notes.push(Note {
                kind,
                id: id.into(),
                text: format!("{kind:?}"),
                citation: None,
                citation_frame: None,
                protected_citations: Vec::new(),
                is_protected: false,
            });
        }
        document.renumber();
        let mut stage = ro_stage::Stage::new(800.0, 800.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &document,
                scale: 1.0,
            })
        });
        assert_eq!(layout.placed.len(), 2);
        assert_eq!(layout.placed[1].galley.text(), "1. Footnote");
        let text = ro_writer::Selection::within(ParagraphId(1), 0.."Итог".len());
        let mark = ro_writer::Selection::within(
            ParagraphId(1),
            0.."Итог".len() + ro_writer::OBJECT.len_utf8(),
        );
        assert_eq!(layout.count(None, false), (1, 1));
        assert_eq!(layout.count(None, true), (1, 2));
        assert_eq!(layout.count(Some(text), true), (1, 1));
        assert_eq!(layout.count(Some(mark), true), (1, 2));
    }

    #[test]
    fn page_boundaries_match_word_16_118() {
        let mut paragraphs = Vec::new();
        for (id, label, rows) in [(1, "Начало", 5), (2, "Абзац", 6), (3, "Целиком", 6)]
        {
            let text = (1..=rows)
                .map(|row| format!("{label} {row}"))
                .collect::<Vec<_>>()
                .join("\n");
            let mut p = Paragraph::new(ParagraphId(id), &text);
            p.format.line = Some(LineSpacing::Exact(360));
            p.format.space_before = Some(120);
            p.format.space_after = Some(80);
            p.format.indent_start = Some(600);
            p.format.indent_end = Some(400);
            p.format.indent_first = Some(-200);
            p.format.keep_lines = Some(id == 3);
            paragraphs.push(p);
        }
        let mut document = Document::from_paragraphs(paragraphs);
        document.last_section.page = ro_writer::PageSetup {
            width: 6500,
            height: 3700,
            margin_top: 300,
            margin_bottom: 300,
            margin_left: 500,
            margin_right: 500,
            ..Default::default()
        };
        let mut stage = ro_stage::Stage::new(800.0, 800.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &document,
                scale: 1.0,
            })
        });
        assert_eq!(layout.count(None, false), (3, 17));
        let first = "Абзац 1\nАбзац 2\n".len();
        let span = |from, to| Some(ro_writer::Selection::within(ParagraphId(2), from..to));
        assert_eq!(layout.count(span(0, first), false), (1, 2));
        assert_eq!(layout.count(span(first, first + 2), false), (1, 1));
        assert_eq!(layout.count(span(0, first + 2), false), (2, 3));
        let rows = &layout.placed[0].galley.rows;
        let x = |n: usize| rows[n].rect().left() + rows[n].glyphs[0].pos.x;
        assert!((x(1) - x(0) - 10.0).abs() < 0.01);
        let parts: Vec<_> = layout
            .placed
            .iter()
            .flat_map(|p| &p.pieces)
            .map(|part| (part.page, part.rows.clone(), part.y))
            .collect();
        assert_eq!(
            parts,
            [
                (0, 0..5, 21.0),
                (0, 0..2, 117.0),
                (1, 2..6, 15.0),
                (2, 0..6, 15.0)
            ]
        );
    }

    #[test]
    fn auto_gaps_collapse_across_rows_and_stay_inside_the_cell_and_list() {
        let mut a = Paragraph::new(ParagraphId(1), "А\nБ");
        let mut b = Paragraph::new(ParagraphId(2), "В");
        for p in [&mut a, &mut b] {
            p.format.auto_before = Some(true);
            p.format.auto_after = Some(true);
            p.format.space_after = Some(900);
            p.format.line = Some(LineSpacing::Exact(360));
        }
        let doc = Document::from_paragraphs(vec![a.clone(), b.clone()]);
        let mut stage = ro_stage::Stage::new(800.0, 600.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &doc,
                scale: 1.0,
            })
        });
        let first = &layout.placed[0].pieces[0];
        let second = &layout.placed[1].pieces[0];
        assert_eq!(first.rows, 0..2);
        assert_eq!(first.y, layout.pages[0].sheet.top);
        assert!((second.y - first.y - (36.0 + 14.0)).abs() < 0.01);
        b.format.page_break_before = Some(true);
        let broken = Document::from_paragraphs(vec![a.clone(), b.clone()]);
        let mut pages = Layout::default();
        stage.frame(vec![], |ui| {
            pages.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &broken,
                scale: 1.0,
            })
        });
        assert_eq!(pages.placed[1].pieces[0].page, 1);
        assert_eq!(pages.placed[1].pieces[0].y, first.y);
        b.format.page_break_before = None;
        for p in [&mut a, &mut b] {
            p.place = Place::Cell {
                table: 0,
                row: 0,
                column: 0,
            };
        }
        let cell = Document::from_paragraphs(vec![a.clone(), b.clone()]);
        assert_eq!(paragraph_gaps(&cell, 0), (0, 280));
        assert_eq!(paragraph_gaps(&cell, 1), (280, 0));
        for p in [&mut a, &mut b] {
            p.list = Some(ro_writer::ListMark {
                list: "4".into(),
                level: 0,
                label: String::new(),
                number: 1,
            });
        }
        let list = Document::from_paragraphs(vec![a.clone(), b.clone()]);
        assert_eq!(paragraph_gaps(&list, 0), (0, 0));
        assert_eq!(paragraph_gaps(&list, 1), (0, 0));
        b.place = Place::Cell {
            table: 0,
            row: 0,
            column: 1,
        };
        b.format.auto_before = Some(false);
        b.format.space_before = Some(80);
        let separate = Document::from_paragraphs(vec![a, b]);
        assert_eq!(paragraph_gaps(&separate, 0), (0, 0));
        assert_eq!(paragraph_gaps(&separate, 1), (80, 0));
    }

    #[test]
    fn word_compatibility_adds_numeric_gaps_even_with_auto_flags() {
        let mut a = Paragraph::new(ParagraphId(1), "А");
        a.format.line = Some(LineSpacing::Exact(360));
        a.format.auto_before = Some(true);
        a.format.auto_after = Some(true);
        a.format.space_before = Some(120);
        a.format.space_after = Some(300);
        let mut b = a.clone();
        b.id = ParagraphId(2);
        let mut doc = Document::from_paragraphs(vec![a, b]);
        doc.adds_paragraph_spacing = true;
        let mut stage = ro_stage::Stage::new(800.0, 600.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &doc,
                scale: 1.0,
            })
        });
        let first = &layout.placed[0].pieces[0];
        let second = &layout.placed[1].pieces[0];
        assert_eq!(first.y, layout.pages[0].sheet.top + 6.0);
        assert!((second.y - first.y - (18.0 + 15.0 + 6.0)).abs() < 0.01);
        let mut blank = Document::from_paragraphs(vec![Paragraph::new(ParagraphId(1), "")]);
        blank.adds_paragraph_spacing = true;
        assert_eq!(paragraph_gaps(&blank, 0), (0, 160));
    }

    #[test]
    fn spacing_and_indents_scale_with_the_page() {
        let mut a = Paragraph::new(ParagraphId(1), "Строка\nСтрока");
        a.format.line = Some(LineSpacing::Exact(360));
        a.format.space_after = Some(120);
        a.format.indent_start = Some(600);
        a.format.indent_first = Some(-200);
        a.format.indent_end = Some(400);
        let mut b = Paragraph::new(ParagraphId(2), "Текст");
        b.format.line = Some(LineSpacing::AtLeast(600));
        b.format.space_before = Some(200);
        let document = Document::from_paragraphs(vec![a, b]);
        let mut stage = ro_stage::Stage::new(800.0, 600.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        for scale in [1.0, 2.0] {
            stage.frame(vec![], |ui| {
                layout.update(&mut Shaper {
                    ctx: ui.ctx(),
                    fonts: &mut kit.fonts,
                    document: &document,
                    scale,
                })
            });
            let sheet = layout.pages[0].sheet;
            let a = &layout.placed[0];
            let b = &layout.placed[1].pieces[0];
            let close = |actual: f32, expected: f32| {
                assert!(
                    (actual - expected * scale).abs() < 0.01,
                    "{actual} != {expected} x {scale}"
                )
            };
            close(a.x - sheet.left, 20.0);
            close(sheet.body_width() - a.width, 40.0);
            close(a.pieces[0].height, 36.0);
            close(b.y - a.pieces[0].y, 46.0);
            close(b.height, 30.0);
        }
    }
}
