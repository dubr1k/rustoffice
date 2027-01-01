//! Участок текста: абзацы, ячейки, строки и всё, что стоит внутри них.

use ro_manuscript::{Block, Break, Flow, NO_LIST, Paragraph, Piece, TextLook};

use super::look::{self, Marks};
use super::paragraphs::State;
use super::{Reader, rows, styles};
use crate::text::Run;

const CELL: u16 = 0x07;
const PAGE: u16 = 0x0C;
const PARAGRAPH: u16 = 0x0D;

impl Reader<'_> {
    /// Читает участок в блоки. У основного текста отмечает, сколько блоков
    /// было к концу каждого раздела.
    pub(super) fn story(
        &mut self,
        (start, end): (u32, u32),
        mut cuts: Option<&mut Vec<usize>>,
    ) -> Vec<Block> {
        let mut flow = Flow::default();
        let mut at = start;
        while at < end {
            let last = self.paragraph_end(at, end);
            self.paragraph(at, last, &mut flow);
            at = last + 1;
            if let Some(cuts) = &mut cuts {
                let ends = self.sections.iter().skip(cuts.len());
                let count = ends.take_while(|(end, _)| *end <= at).count();
                if count > 0 {
                    flow.close_tables(0);
                    cuts.extend(std::iter::repeat_n(flow.blocks.len(), count));
                }
            }
        }
        flow.close_tables(0);
        flow.blocks
    }

    /// Знак, которым кончается абзац.
    fn paragraph_end(&self, start: u32, end: u32) -> u32 {
        for at in start..end {
            match self.text.unit(at) {
                Some(CELL | PARAGRAPH) | None => return at,
                Some(PAGE) => {
                    // Тот же знак внутри абзаца — разрыв страницы.
                    let is_cut = self.sections.binary_search_by_key(&(at + 1), |own| own.0);
                    if is_cut.is_ok() || self.text.is_last(&self.paragraphs, at) {
                        return at;
                    }
                }
                Some(_) => {}
            }
        }
        end - 1
    }

    fn paragraph(&mut self, start: u32, last: u32, flow: &mut Flow) {
        let (data, changes) = self.text.paragraph(&self.paragraphs, last);
        let (head, data) = data.split_at(data.len().min(2));
        let style = head.first_chunk().map_or(0, |raw| u16::from_le_bytes(*raw));
        let mut state = State::styled(style);
        state.apply(data, self.data);
        state.apply(changes, self.data);
        let mark = self.text.unit(last);
        let is_cell = mark == Some(CELL) && !state.is_row_end
            || mark == Some(PARAGRAPH) && state.is_inner_cell;
        let is_row = mark == Some(CELL) && state.is_row_end || state.is_inner_row;
        let level = match state.depth() {
            0 if is_cell || is_row => 1,
            depth => depth.min(ro_manuscript::MAX_DEPTH),
        };
        if is_row {
            let mut plan = rows::style(data, self.data)
                .map(|style| styles::table_plan(&self.sheet, style))
                .unwrap_or_default();
            rows::apply(data, &mut plan, self.data);
            rows::apply(changes, &mut plan, self.data);
            flow.close_tables(level);
            if flow.tables.len() == level
                && let Some(table) = flow.tables.last_mut()
            {
                table.end_row(plan);
            }
            return;
        }
        let style = self.sheet.paragraph(state.style);
        self.runs(start, last, style.as_ref(), flow);
        if !matches!(mark, Some(CELL | PARAGRAPH | PAGE)) {
            // Участок без знака абзаца в конце: последний знак — текст.
            self.runs(last, last + 1, style.as_ref(), flow);
        } else if mark == Some(PAGE) && !self.is_section_end(last) {
            flow.line.piece(Piece::Break(Break::Page));
        }
        self.events(last, flow);
        let run = self.text.run(&self.characters, last, last + 1);
        let (mut mark, _) = self.look(&run, style.as_ref());
        mark.revision = None;
        let mut paragraph = Paragraph {
            style: style.filter(|_| state.style != 0),
            mark,
            ..Paragraph::default()
        };
        paragraph.look = self.listed(state, &paragraph);
        let (pieces, next) = std::mem::take(&mut flow.line).finish();
        paragraph.pieces = pieces;
        flow.line = next;
        flow.push(level, paragraph);
        if is_cell && let Some(table) = flow.tables.last_mut() {
            table.end_cell();
        }
    }

    fn is_section_end(&self, at: u32) -> bool {
        let found = self.sections.binary_search_by_key(&(at + 1), |own| own.0);
        found.is_ok()
    }

    /// Оформление абзаца вместе со списком.
    fn listed(&mut self, state: State, paragraph: &Paragraph) -> ro_manuscript::ParagraphLook {
        let mut look = state.look;
        let inherited = || self.manuscript.paragraph_look(paragraph).list;
        look.list = match (state.list, state.level) {
            (Some(0), _) => inherited().map(|_| (NO_LIST, 0)),
            (Some(number), level) => {
                let level = level.unwrap_or_default();
                self.lists.place(number).map(|place| (place, level))
            }
            // Назван только уровень: сам список задаёт стиль.
            (None, Some(level)) => inherited()
                .filter(|(place, own)| *place != NO_LIST && *own != level)
                .map(|(place, _)| (place, level)),
            (None, None) => None,
        };
        look
    }

    /// Оформление знаков поверх стиля абзаца.
    fn look(&self, run: &Run, style: Option<&String>) -> (TextLook, Marks) {
        let mut own = TextLook::default();
        let mut marks = Marks::default();
        let base = |look: &TextLook| styles::base_text(&self.manuscript, style, look);
        for data in [run.data, run.changes] {
            look::text(data, &mut own, &mut marks, &self.sheet, &base);
        }
        own.revision = marks.revision(&self.sheet);
        (own, marks)
    }

    fn runs(&mut self, start: u32, end: u32, style: Option<&String>, flow: &mut Flow) {
        let mut at = start;
        while at < end {
            let run = self.text.run(&self.characters, at, end);
            let (look, marks) = self.look(&run, style);
            let mut units = Vec::new();
            for place in run.start..run.end {
                if self.marks.has_event(place) {
                    write(&mut units, &look, flow);
                    self.events(place, flow);
                }
                let Some(unit) = self.text.unit(place) else {
                    break;
                };
                match unit {
                    0x09 | 0x20..=0x27 | 0x29.. => units.push(unit),
                    0x28 if marks.symbol.is_none() => units.push(unit),
                    0x1E => units.push(0x2011),
                    0x1F => units.push(0x00AD),
                    _ => {
                        write(&mut units, &look, flow);
                        self.special(place, unit, &look, &marks, flow);
                    }
                }
            }
            write(&mut units, &look, flow);
            at = run.end;
        }
    }

    /// Закладки и примечания, которые начинаются или кончаются здесь.
    fn events(&mut self, at: u32, flow: &mut Flow) {
        for piece in self.marks.take(at) {
            flow.line.piece(piece);
        }
    }

    /// Знак, который значит не букву.
    fn special(&mut self, at: u32, unit: u16, look: &TextLook, marks: &Marks, flow: &mut Flow) {
        match unit {
            0x0B => flow.line.piece(Piece::Break(Break::Line)),
            0x0C => flow.line.piece(Piece::Break(Break::Page)),
            0x0E => flow.line.piece(Piece::Break(Break::Column)),
            0x13 => flow.line.begin(),
            0x14 => flow.line.separate(),
            0x15 => {
                if flow.line.discard_unsafe_code() {
                    self.lost.add(crate::lost::Loss::Field);
                }
                flow.line.end();
            }
            0x28 => {
                let (font, code) = marks.symbol.unwrap_or_default();
                // Знаки символьных шрифтов живут в частной области Unicode.
                let code = match code {
                    0x20..=0xFF => 0xF000 | code,
                    code => code,
                };
                let look = TextLook {
                    font: self.sheet.font(font).or_else(|| look.font.clone()),
                    ..look.clone()
                };
                write(&mut vec![code], &look, flow);
            }
            0x01 => {
                let place = marks.picture.filter(|_| !marks.is_data);
                if let Some(place) = place {
                    self.inline(place, flow);
                }
            }
            0x02 => {
                if let Some(note) = self.marks.note(at) {
                    flow.line.piece(Piece::Note(note, look.clone()));
                }
            }
            0x08 => self.floating(at, flow),
            _ => {}
        }
    }
}

fn write(units: &mut Vec<u16>, look: &TextLook, flow: &mut Flow) {
    if units.is_empty() {
        return;
    }
    let text = String::from_utf16_lossy(units);
    units.clear();
    if flow.line.in_code() {
        flow.line.code(&text);
    } else {
        flow.line.text(&text, look);
    }
}
