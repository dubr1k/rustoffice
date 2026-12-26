//! Обычные сноски внизу листа, на который попал их знак. Концевые стоят после
//! текста документа.

use std::collections::hash_map::Entry;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Galley, Rect, pos2, vec2};
use ro_pages::Block;
use ro_view_kit::caret;
use ro_writer::{Note, NoteKind, ObjectKind, Paragraph, ParagraphId, RevisionKind, TextFormat};

use crate::layout::{Flow, Layout, Owner, Piece, Placed, row_top};
use crate::shape::{Shaper, twips};

/// Длина черты над сносками, как в Word: два дюйма.
const RULE: i32 = 2880;
/// Промежуток между текстом и первой сноской.
const GAP: i32 = 240;

pub(crate) fn gap(scale: f32) -> f32 {
    twips(GAP, scale)
}

/// Позиции неудалённых знаков сноски в основном тексте и длина её вёрстки.
/// У концевой сноски число строк определится в конце документа.
#[derive(Default)]
pub(crate) struct NoteLines {
    pub marks: Vec<(usize, usize)>,
    pub lines: usize,
}

/// Сноска, которая ждёт своего листа.
pub(crate) struct Footnote {
    /// Абзац со знаком: номер в `placed` и строка в нём.
    pub owner: usize,
    pub row: usize,
    galley: Arc<Galley>,
    x: f32,
    width: f32,
}

impl Footnote {
    pub fn height(&self) -> f32 {
        row_top(&self.galley, usize::MAX)
    }
}

/// Сноски одного раздела на одном листе. У каждой колонки свои.
struct Shelf {
    page: usize,
    height: f32,
    columns: Vec<(f32, Vec<Footnote>)>,
}

/// Сноски всех листов. Разделы одного листа стоят друг над другом.
#[derive(Default)]
pub(crate) struct Shelves {
    shelves: Vec<Shelf>,
    /// Черты над сносками: лист и место.
    pub rules: Vec<(usize, Rect)>,
}

impl Shelves {
    pub fn clear(&mut self) {
        self.shelves.clear();
        self.rules.clear();
    }

    /// Высота сносок, которые уже стоят на листе.
    pub fn height(&self, page: usize) -> f32 {
        let own = self.shelves.iter().rev();
        let own = own.take_while(|shelf| shelf.page >= page);
        own.filter(|shelf| shelf.page == page)
            .map(|shelf| shelf.height)
            .sum()
    }
}

/// Текст сноски вместе с её номером.
pub(crate) fn galley(shaper: &mut Shaper<'_>, note: &Note, width: f32) -> Arc<Galley> {
    let document = shaper.document;
    // В файле у сносок кегль 10 и шрифт обычного текста документа.
    let direct = TextFormat {
        half_points: Some(20),
        ..TextFormat::default()
    };
    let plain = Paragraph::new(ParagraphId(0), "");
    let format = document.text_format(&plain, &direct);
    let glyphs = shaper.glyphs(&format, None);
    let label = document.note_label(note.kind, &note.id);
    let text = format!("{}. {}", label.unwrap_or_default(), note.text);
    let mut job = LayoutJob::single_section(text, glyphs);
    job.wrap.max_width = width;
    shaper.ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

pub(crate) fn placed(galley: Arc<Galley>, x: f32, width: f32) -> Placed {
    Placed {
        paragraph: None,
        galley,
        objects: Vec::new(),
        fills: Vec::new(),
        picture: None,
        exclusion: None,
        x,
        start: 0.0,
        width,
        pieces: Vec::new(),
        cell: None,
        cuts: Vec::new(),
    }
}

impl Flow<'_> {
    /// Находит в свёрстанном абзаце знаки сносок. Сноска стоит у первого из
    /// знаков с её номером.
    pub fn collect_notes(&mut self, shaper: &mut Shaper<'_>, index: usize, owner: usize) {
        let document = shaper.document;
        if document.notes.is_empty() {
            return;
        }
        let paragraph = &document.paragraphs()[index];
        if paragraph.content.objects().is_empty() {
            return;
        }
        let marks = paragraph.text().chars().enumerate();
        let marks = marks.filter(|(_, symbol)| *symbol == ro_writer::OBJECT);
        for ((at, _), (object, format)) in marks.zip(paragraph.content.styled_objects()) {
            let kind = match object.kind {
                ObjectKind::Footnote => NoteKind::Footnote,
                ObjectKind::Endnote => NoteKind::Endnote,
                _ => continue,
            };
            let key = (kind, object.label.clone());
            let (stats, first) = match self.layout.note_lines.entry(key) {
                Entry::Vacant(slot) => (slot.insert(NoteLines::default()), true),
                Entry::Occupied(slot) => (slot.into_mut(), false),
            };
            // Удалённый знак виден в режиме исправлений, но не входит в статистику.
            if !matches!(&format.revision, Some(mark) if mark.kind == RevisionKind::Deleted) {
                stats.marks.push((owner, at));
            }
            if !first || kind == NoteKind::Endnote {
                continue;
            }
            let Some(note) = document.note(kind, &object.label) else {
                continue;
            };
            let (x, width) = self.note_room;
            let galley = galley(shaper, note, width);
            stats.lines = galley.rows.len();
            let text = &self.layout.placed[owner].galley;
            let row = caret::symbol(text, at).map_or(0, |(row, _)| row);
            self.footnotes.push(Footnote {
                owner,
                row,
                galley,
                x,
                width,
            });
        }
    }

    /// Высота сносок к строкам абзаца.
    pub fn note_heights(&self, owner: usize, rows: std::ops::Range<usize>) -> Vec<f32> {
        if self.has_loose_notes {
            return Vec::new();
        }
        let own = self.footnotes.iter().filter(|note| note.owner == owner);
        let mut output = Vec::new();
        for note in own.filter(|note| rows.contains(&note.row)) {
            let at = note.row - rows.start;
            output.resize(output.len().max(at + 1), 0.0);
            output[at] += note.height();
        }
        output
    }

    /// Сноски раздела с колонками разной ширины идут после его текста: перенос
    /// строк там становится известен только вместе с разбиением на колонки.
    pub fn trail_notes(&mut self, scale: f32) {
        for (index, note) in std::mem::take(&mut self.footnotes).into_iter().enumerate() {
            self.push_note(note.galley, (note.x, note.width), index == 0, scale);
        }
    }

    /// Ставит сноску в общий поток текста.
    pub fn push_note(
        &mut self,
        galley: Arc<Galley>,
        (x, width): (f32, f32),
        is_first: bool,
        scale: f32,
    ) {
        self.blocks.push(Block {
            rows: crate::layout::row_heights(&galley),
            before: if is_first { twips(360, scale) } else { 0.0 },
            ..Block::default()
        });
        self.owners.push(Owner::Text(self.layout.placed.len(), 0));
        self.layout.placed.push(placed(galley, x, width));
    }
}

impl Layout {
    /// Раздаёт сноски раздела листам, на которых оказались их знаки.
    pub fn shelve(&mut self, notes: Vec<Footnote>, scale: f32) {
        let from = self.shelves.shelves.len();
        for note in notes {
            let Some(piece) = self.placed[note.owner].piece_of(note.row) else {
                continue;
            };
            let (page, shift) = (piece.page, piece.shift);
            let shelves = &mut self.shelves.shelves;
            let known = shelves[from..].iter().position(|own| own.page == page);
            let at = known.map_or(shelves.len(), |at| from + at);
            if known.is_none() {
                shelves.push(Shelf {
                    page,
                    height: 0.0,
                    columns: Vec::new(),
                });
            }
            let columns = &mut shelves[at].columns;
            match columns.iter_mut().find(|(own, _)| *own == shift) {
                Some((_, notes)) => notes.push(note),
                None => columns.push((shift, vec![note])),
            }
        }
        for shelf in &mut self.shelves.shelves[from..] {
            let heights = shelf.columns.iter().map(|(_, notes)| height(notes));
            shelf.height = gap(scale) + heights.fold(0.0, f32::max);
        }
        self.shelves.shelves[from..].sort_by_key(|shelf| shelf.page);
    }

    /// Ставит сноски на места, когда известны все разделы каждого листа.
    pub fn settle_notes(&mut self, scale: f32) {
        let shelves = std::mem::take(&mut self.shelves.shelves);
        for index in 0..shelves.len() {
            let shelf = &shelves[index];
            let below = shelves[index..].iter();
            let below = below.filter(|own| own.page == shelf.page);
            let left: f32 = below.map(|own| own.height).sum();
            let sheet = self.pages[shelf.page].sheet;
            // Сноска выше листа начинается у верхнего поля и уходит за нижнее.
            let top = (sheet.top + sheet.body_height() - left).max(sheet.top);
            for (shift, notes) in &shelf.columns {
                let mut y = top + shelf.height - height(notes);
                let first = &notes[0];
                let start = pos2(first.x + shift, y - gap(scale) * 0.4);
                let length = twips(RULE, scale).min(first.width);
                let rule = Rect::from_min_size(start, vec2(length, 0.0));
                self.shelves.rules.push((shelf.page, rule));
                for note in notes {
                    let height = note.height();
                    let mut own = placed(Arc::clone(&note.galley), note.x, note.width);
                    own.pieces.push(Piece {
                        shift: *shift,
                        page: shelf.page,
                        y,
                        height,
                        from: 0.0,
                        rows: 0..note.galley.rows.len(),
                        is_copy: false,
                    });
                    self.placed.push(own);
                    y += height;
                }
            }
        }
    }
}

fn height(notes: &[Footnote]) -> f32 {
    notes.iter().map(Footnote::height).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_writer::{Column, Columns, Document, InlineObject, Place, Section, SectionStart};

    /// Абзац из строк, в указанной строке стоит знак сноски.
    fn marked(id: u32, rows: usize, note: Option<(usize, &str)>) -> Paragraph {
        let mut output = Paragraph::new(ParagraphId(id), "");
        for row in 0..rows {
            let end = if row + 1 < rows { "\n" } else { "" };
            output
                .content
                .push_text(&format!("Строка {id}.{row}"), Default::default());
            if let Some((_, label)) = note.filter(|(at, _)| *at == row) {
                let mark = InlineObject::new(ObjectKind::Footnote, label);
                output.content.push_object(mark, Default::default());
            }
            output.content.push_text(end, Default::default());
        }
        output
    }

    fn document(paragraphs: Vec<Paragraph>, notes: &[&str]) -> Document {
        let mut document = Document::from_paragraphs(paragraphs);
        let notes = notes.iter().map(|id| Note {
            kind: NoteKind::Footnote,
            id: (*id).into(),
            text: format!("Сноска {id}"),
            citation: None,
            citation_frame: None,
            protected_citations: Vec::new(),
            is_protected: false,
        });
        document.notes.extend(notes);
        document.renumber();
        document
    }

    fn layout(document: &Document) -> Layout {
        let mut stage = ro_stage::Stage::new(800.0, 800.0);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document,
                scale: 1.0,
            })
        });
        layout
    }

    /// Текст, лист, верх и низ каждой сноски.
    fn notes(layout: &Layout) -> Vec<(String, usize, f32, f32)> {
        let own = layout.placed.iter().filter(|own| own.paragraph.is_none());
        own.map(|own| {
            let piece = &own.pieces[0];
            let text = own.galley.text().to_owned();
            (text, piece.page, piece.y, piece.y + piece.height)
        })
        .collect()
    }

    /// Низ обычного текста на листе.
    fn text_bottom(layout: &Layout, page: usize) -> f32 {
        let own = layout.placed.iter().filter(|own| own.paragraph.is_some());
        let pieces = own.flat_map(|own| &own.pieces);
        pieces
            .filter(|piece| piece.page == page)
            .map(|piece| piece.y + piece.height)
            .fold(0.0, f32::max)
    }

    fn body_bottom(layout: &Layout, page: usize) -> f32 {
        let sheet = layout.pages[page].sheet;
        sheet.top + sheet.body_height()
    }

    #[test]
    fn notes_stand_at_the_bottom_of_the_page_with_their_mark() {
        let paragraphs = vec![
            marked(0, 3, Some((1, "5"))),
            marked(1, 120, Some((100, "2"))),
            marked(2, 1, None),
        ];
        let layout = layout(&document(paragraphs, &["2", "5"]));
        let notes = notes(&layout);
        assert_eq!(notes[0].0, "1. Сноска 5");
        assert_eq!(notes[1].0, "2. Сноска 2");
        let long = &layout.placed[1];
        assert_eq!(
            (notes[0].1, notes[1].1),
            (0, long.piece_of(100).unwrap().page)
        );
        assert!(notes[1].1 > 0);
        for (_, page, top, bottom) in &notes {
            assert!((bottom - body_bottom(&layout, *page)).abs() < 0.1);
            assert!(text_bottom(&layout, *page) < *top);
        }
        assert_eq!(layout.shelves.rules.len(), 2);
    }

    #[test]
    fn a_note_in_a_table_stays_with_its_row() {
        let mut paragraphs = vec![marked(0, 40, None)];
        for row in 0..12 {
            let note = (row == 11).then_some((0, "1"));
            let mut own = marked(row + 1, 2, note);
            own.place = Place::Cell {
                table: 0,
                row,
                column: 0,
            };
            paragraphs.push(own);
        }
        let mut document = document(paragraphs, &["1"]);
        document.tables = vec![ro_writer::Table {
            rows: 12,
            columns: 1,
            ..Default::default()
        }];
        let layout = layout(&document);
        let notes = notes(&layout);
        let mark = layout.placed.iter().find(|own| own.paragraph == Some(12));
        let mark = &mark.unwrap().pieces[0];
        assert_eq!(notes[0].1, mark.page);
        assert!(text_bottom(&layout, mark.page) < notes[0].2);
    }

    #[test]
    fn sections_of_one_sheet_do_not_cover_each_other() {
        let mut first = marked(0, 4, Some((0, "1")));
        first.section = Some(Box::default());
        let paragraphs = vec![first, marked(1, 60, Some((1, "2"))), marked(2, 4, None)];
        let mut document = document(paragraphs, &["1", "2"]);
        for count in [1, 2] {
            document.last_section = Section {
                start: SectionStart::Continuous,
                columns: Columns {
                    count,
                    ..Columns::default()
                },
                ..Section::default()
            };
            let layout = layout(&document);
            let notes = notes(&layout);
            assert_eq!((notes[0].1, notes[1].1), (0, 0), "{count}");
            assert!(notes[0].3 < notes[1].2, "{count}: {notes:?}");
            assert!(text_bottom(&layout, 0) < notes[0].2, "{count}: {notes:?}");
            assert!((notes[1].3 - body_bottom(&layout, 0)).abs() < 0.1);
        }
    }

    /// Поля нового раздела начинают действовать со следующего листа.
    #[test]
    fn a_continuous_section_stays_on_the_sheet_with_other_margins() {
        let mut first = marked(0, 4, Some((0, "1")));
        first.section = Some(Box::default());
        let mut document = document(vec![first, marked(1, 200, None)], &["1"]);
        let last = &mut document.last_section;
        last.start = SectionStart::Continuous;
        last.page.margin_top += 3000;
        last.page.margin_bottom += 1500;
        let layout = layout(&document);
        let pieces = &layout.placed[1].pieces;
        let above = &layout.placed[0].pieces[0];
        assert_eq!((pieces[0].page, pieces[1].page), (0, 1));
        assert!(pieces[0].y - (above.y + above.height) < 30.0);
        // Текст заполняет лист до поля и сносок первого раздела.
        let note = &notes(&layout)[0];
        assert!(text_bottom(&layout, 0) < note.2);
        assert!(note.2 - text_bottom(&layout, 0) < 60.0);
        let second = twips(document.last_section.page.margin_top as i32, 1.0);
        assert!((pieces[1].y - second).abs() < 0.1);
    }

    #[test]
    fn uneven_columns_keep_notes_after_their_text() {
        let mut document = document(vec![marked(0, 5, Some((0, "1")))], &["1"]);
        let side = |width, gap| Column { width, gap };
        document.last_section.columns = Columns {
            count: 2,
            own: vec![side(5000, 400), side(2600, 0)],
            ..Columns::default()
        };
        let layout = layout(&document);
        assert_eq!(notes(&layout).len(), 1);
        assert!(layout.shelves.rules.is_empty());
    }
}
