//! Ввод с клавиатуры: набор, удаление и движение каретки.

use egui::vec2;
use ro_view_kit::{Input, Motion, caret};
use ro_writer::{Axis, Document, EditError, ListEdit, Place, Position, Selection, WriterSession};

use crate::layout::{Piece, Placed};
use crate::view::{WriterView, commit, position_in};

impl WriterView {
    pub(crate) fn input(
        &mut self,
        session: &mut WriterSession,
        input: Input,
        scale: f32,
        editable: bool,
    ) -> Result<(), EditError> {
        if let Input::Move { motion, extend } = input {
            let head = self.moved(session.model(), session.selection(), motion, extend, scale);
            let vertical = matches!(
                motion,
                Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown
            );
            if !vertical {
                self.goal = None;
            }
            self.settle();
            let anchor = if extend {
                session.selection().anchor
            } else {
                head
            };
            session.select(Selection { anchor, head });
            return Ok(());
        }
        if !editable {
            return Ok(());
        }
        self.goal = None;
        let selection = *session.selection();
        let document = session.model();
        let typed = match &input {
            Input::Text(text) | Input::Commit(text) => Some(text.as_str()),
            Input::Enter { .. } => Some(""),
            _ => None,
        };
        if let Some(typed) = typed
            && self.type_in_shape(session, typed).is_some()
        {
            self.preedit.clear();
            return Ok(());
        }
        match input {
            Input::Text(text) => {
                self.preedit.clear();
                let transaction = document.insert_text(&selection, &text)?;
                if !selection.is_caret() {
                    self.settle();
                }
                commit(session, transaction, Some(self.burst))?;
                // Слово с пробелом после него — один шаг отмены.
                if text.ends_with(char::is_whitespace) {
                    self.settle();
                }
            }
            Input::Commit(text) => {
                self.preedit.clear();
                self.settle();
                let transaction = document.insert_text(&selection, &text)?;
                commit(session, transaction, None)?;
            }
            Input::Preedit(text) => self.preedit = text,
            Input::Enter { .. } => {
                self.settle();
                let transaction = match leaves_list(document, &selection) {
                    true => document.set_list(&selection, None)?,
                    false => document.insert_text(&selection, "\n")?,
                };
                commit(session, transaction, None)?;
                self.settle();
            }
            Input::Tab { back } => self.tab(session, back)?,
            Input::Backspace { word } => {
                let start = Position::new(selection.head.paragraph, 0);
                let transaction = if leaves_list_at_start(document, &selection) {
                    document.set_list(&selection, None)?
                } else if word && selection.is_caret() && selection.head != start {
                    let head = word_edge(document, selection.head, false);
                    document.delete_selection(&Selection { head, ..selection })?
                } else {
                    document.delete_backward(&selection)?
                };
                commit(session, transaction, Some(u64::MAX - self.burst))?;
            }
            Input::Delete { word } => {
                let transaction = if word && selection.is_caret() {
                    let head = word_edge(document, selection.head, true);
                    document.delete_forward(&Selection { head, ..selection })?
                } else {
                    document.delete_forward(&selection)?
                };
                commit(session, transaction, Some(u64::MAX - self.burst))?;
            }
            Input::Escape if selection.is_caret() && self.preedit.is_empty() => {
                ro_writer::close_band(session);
                self.leave();
            }
            Input::Escape => {
                self.preedit.clear();
                session.select(Selection::caret(selection.head));
            }
            Input::Move { .. } => {}
        }
        Ok(())
    }

    /// В таблице Tab переходит по ячейкам, в списке меняет уровень пункта.
    fn tab(&mut self, session: &mut WriterSession, back: bool) -> Result<(), EditError> {
        let selection = *session.selection();
        let document = session.model();
        let paragraph = document.paragraph(selection.head.paragraph)?;
        if let Place::Cell { .. } = paragraph.place {
            if let Some(target) = next_cell(document, paragraph.place, selection.head, back) {
                session.select(target);
            } else if !back
                && let Some((table, row, count)) =
                    document.selected_lines(&Selection::caret(selection.head), Axis::Rows)
            {
                // Tab в последней ячейке добавляет строку, как в Word.
                let transaction = document.insert_table_lines(table, Axis::Rows, row + count, 1)?;
                return commit(session, transaction, None);
            }
            return Ok(());
        }
        let transaction = match &paragraph.list {
            Some(_) => {
                let step = if back { -1 } else { 1 };
                document.edit_list(&selection, &ListEdit::Shift(step))?
            }
            None if back => return Ok(()),
            None => document.insert_text(&selection, "\t")?,
        };
        commit(session, transaction, None)
    }

    fn moved(
        &mut self,
        document: &Document,
        selection: &Selection,
        motion: Motion,
        extend: bool,
        scale: f32,
    ) -> Position {
        let head = document.clamp(selection.head);
        let (start, end) = document.ordered(selection);
        let collapses = !extend && !selection.is_caret();
        match motion {
            Motion::Left if collapses => start,
            Motion::Right if collapses => end,
            Motion::Left => document.previous(head),
            Motion::Right => document.next(head),
            Motion::WordLeft => word_edge(document, head, false),
            Motion::WordRight => word_edge(document, head, true),
            Motion::LineStart | Motion::LineEnd => {
                self.line_edge(document, head, motion == Motion::LineEnd)
            }
            Motion::Start => document
                .paragraphs()
                .first()
                .map_or(head, |first| Position::new(first.id, 0)),
            Motion::End => document
                .paragraphs()
                .last()
                .map_or(head, |last| Position::new(last.id, last.len())),
            Motion::Up => self.vertical(document, head, false, scale),
            Motion::Down => self.vertical(document, head, true, scale),
            Motion::PageUp => self.screen(document, head, false, scale),
            Motion::PageDown => self.screen(document, head, true, scale),
        }
    }

    fn line_edge(&self, document: &Document, head: Position, end: bool) -> Position {
        let Ok(index) = document.index_of(head.paragraph) else {
            return head;
        };
        let Some(placed) = self.placed(index) else {
            return head;
        };
        let text = document.paragraphs()[index].text();
        let symbol = ro_text::char_at(text, head.offset);
        let symbol = caret::row_edge(&placed.galley, symbol, end);
        Position::new(head.paragraph, ro_text::byte_at(text, symbol))
    }

    /// Соседняя строка. Горизонталь запоминается без масштаба.
    fn vertical(
        &mut self,
        document: &Document,
        head: Position,
        down: bool,
        scale: f32,
    ) -> Position {
        let Some(spot) = self.spot(document, head) else {
            return head;
        };
        let Ok(index) = document.index_of(head.paragraph) else {
            return head;
        };
        let Some(placed) = self.placed(index) else {
            return head;
        };
        let text = document.paragraphs()[index].text();
        let symbol = ro_text::char_at(text, head.offset);
        let shift = placed
            .piece_of(caret::row_of(&placed.galley, symbol))
            .map_or(0.0, |p| p.shift);
        let x = self.goal.unwrap_or((spot.rect.left() - shift) / scale) * scale;
        let inside = caret::vertical(&placed.galley, symbol, x - placed.anchor(), down);
        self.goal = Some(x / scale);
        if let Some(symbol) = inside {
            return Position::new(head.paragraph, ro_text::byte_at(text, symbol));
        }
        let edge = if down {
            spot.rect.bottom()
        } else {
            spot.rect.top()
        };
        let mut best: Option<(f32, &Placed, &Piece)> = None;
        let here = self.layout.order(spot.page, spot.rect.center().y, shift);
        for other in &self.layout.placed {
            if other.paragraph.is_none() || other.paragraph == Some(index) {
                continue;
            }
            for piece in other.pieces.iter().filter(|piece| !piece.is_copy) {
                let bottom = piece.y + piece.height;
                let there = self.layout.order(piece.page, piece.y, piece.shift);
                let (pages, gap) = match down {
                    true => (there.checked_sub(here), piece.y - edge),
                    false => (here.checked_sub(there), edge - bottom),
                };
                let Some(pages) = pages.filter(|pages| *pages > 0 || gap > -1.0) else {
                    continue;
                };
                // На соседней странице важна близость к её краю, а не к строке.
                let gap = match (pages, down) {
                    (0, _) => gap,
                    (_, true) => piece.y,
                    (_, false) => -bottom,
                };
                let side = (other.x - x).max(x - other.x - other.width).max(0.0);
                let cost = pages as f32 * 100_000.0 + gap + side * 10.0;
                if best.is_none_or(|(known, ..)| cost < known) {
                    best = Some((cost, other, piece));
                }
            }
        }
        let Some((_, other, piece)) = best else {
            return self.line_edge(document, head, down);
        };
        let y = if down {
            piece.y
        } else {
            piece.y + piece.height
        };
        position_in(document, other, piece, vec2(x + piece.shift, y))
    }

    fn screen(&mut self, document: &Document, head: Position, down: bool, scale: f32) -> Position {
        let Some(spot) = self.spot(document, head) else {
            return head;
        };
        let x = *self.goal.get_or_insert(spot.rect.left() / scale) * scale;
        let step = (self.height - spot.rect.height() * 2.0).max(spot.rect.height());
        let from = self.layout.pages[spot.page];
        let y = from.top + spot.rect.center().y + if down { step } else { -step };
        let page = self.layout.page_at(y);
        let target = self.layout.pages[page];
        let y = (y - target.top).clamp(0.0, target.sheet.height);
        let x = x + (target.sheet.width - from.sheet.width) * 0.5;
        self.nearest(document, page, vec2(x, y)).unwrap_or(head)
    }
}

/// Начало или конец слова. На краю абзаца каретка переходит в соседний.
fn word_edge(document: &Document, position: Position, forward: bool) -> Position {
    let Ok(paragraph) = document.paragraph(position.paragraph) else {
        return position;
    };
    let text = paragraph.text();
    let offset = match forward {
        true => ro_text::next_word(text, position.offset),
        false => ro_text::previous_word(text, position.offset),
    };
    if offset != position.offset {
        return Position::new(position.paragraph, offset);
    }
    match forward {
        true => document.next(position),
        false => document.previous(position),
    }
}

/// Enter в пустом пункте заканчивает список.
fn leaves_list(document: &Document, selection: &Selection) -> bool {
    let paragraph = document.paragraph(selection.head.paragraph);
    selection.is_caret()
        && paragraph.is_ok_and(|paragraph| paragraph.list.is_some() && paragraph.is_empty())
}

/// Backspace в начале пункта сначала убирает маркер.
fn leaves_list_at_start(document: &Document, selection: &Selection) -> bool {
    let paragraph = document.paragraph(selection.head.paragraph);
    selection.is_caret()
        && selection.head.offset == 0
        && paragraph.is_ok_and(|paragraph| paragraph.list.is_some())
}

fn next_cell(document: &Document, place: Place, head: Position, back: bool) -> Option<Selection> {
    let index = document.index_of(head.paragraph).ok()?;
    let paragraphs = document.paragraphs();
    let is_other = |index: &usize| {
        let other = paragraphs[*index].place;
        other != place
            && matches!((other, place), (Place::Cell { table: a, .. }, Place::Cell { table: b, .. }) if a == b)
    };
    let found = match back {
        true => (0..index).rev().find(is_other)?,
        false => (index + 1..paragraphs.len()).find(is_other)?,
    };
    // В ячейке выделяется всё содержимое, как в Word.
    let target = paragraphs[found].place;
    let mut inside = paragraphs
        .iter()
        .filter(|paragraph| paragraph.place == target);
    let first = inside.next()?;
    let last = inside.next_back().unwrap_or(first);
    Some(Selection {
        anchor: Position::new(first.id, 0),
        head: Position::new(last.id, last.len()),
    })
}
