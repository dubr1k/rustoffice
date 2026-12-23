//! Клавиатура: набор текста в фигуре, сдвиг фигур и переход по слайдам.

use egui::Ui;
use ro_slides::{
    Caret, EMU_PER_POINT, EditError, LINE_BREAK, Selection, Shape, SlideId, SlidesSession,
    SlidesTransaction, TextPlace, TextSpan,
};
use ro_view_kit::{Input, Kit, Motion, caret};

use crate::fit::fit;
use crate::pointer::Drag;
use crate::view::{Place, SlidesView, commit, current, field, place_shapes};

/// Шаг сдвига фигуры стрелкой в пунктах.
const STEP: i64 = 6;

impl SlidesView {
    pub(crate) fn input(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        input: Input,
        place: Place,
        editable: bool,
    ) -> Result<(), EditError> {
        if editable && self.is_tracing(session) {
            return self.trace_input(session, &input);
        }
        // Группа выбрана на боковой панели.
        if self.picked_slides(session).is_some() {
            match input {
                Input::Escape => {
                    self.picks = Default::default();
                    return Ok(());
                }
                Input::Delete { .. } | Input::Backspace { .. } if editable => {
                    return self.remove_picked(session);
                }
                _ => {}
            }
        }
        if input == Input::Escape {
            self.escape(session);
            return Ok(());
        }
        let selection = session.selection().clone();
        let shape = current(session).and_then(|slide| slide.shape(selection.shape?).ok());
        let Some(shape) = shape.cloned() else {
            return browse(session, &input, editable);
        };
        if selection.text.is_some() {
            return self.text_input(ui, kit, session, input, place, editable);
        }
        let fine = ui.input(|input| input.modifiers.command || input.modifiers.alt);
        self.shape_input(ui, kit, session, &shape, input, fine, editable)
    }

    fn escape(&mut self, session: &mut SlidesSession) {
        self.preedit.clear();
        self.settle();
        if !matches!(self.drag, Drag::None) {
            self.drag = Drag::None;
            return;
        }
        let selection = session.selection();
        let next = match (selection.text, selection.shape) {
            (Some(_), Some(shape)) => Selection::shape(selection.slide, shape),
            _ => Selection::slide(selection.slide),
        };
        session.select(next);
    }

    /// Фигуры выделены целиком.
    #[expect(clippy::too_many_arguments, reason = "все части одного нажатия")]
    fn shape_input(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        shape: &Shape,
        input: Input,
        fine: bool,
        editable: bool,
    ) -> Result<(), EditError> {
        let selection = session.selection().clone();
        let has_text = shape.text.is_some() || shape.table.is_some();
        let step = if fine { 1 } else { STEP } * EMU_PER_POINT;
        let (dx, dy) = match input {
            Input::Tab { back } => {
                next_shape(session, back);
                return Ok(());
            }
            Input::Text(ref text) | Input::Commit(ref text) if editable && has_text => {
                self.edit_at_end(session, shape);
                let is_typing = matches!(input, Input::Text(_));
                return self.replace_selection(ui, kit, session, text, is_typing);
            }
            Input::Enter { .. } if editable && has_text => {
                self.edit_at_end(session, shape);
                return Ok(());
            }
            Input::Backspace { .. } | Input::Delete { .. } if editable => {
                let model = session.model();
                let edit = model.remove_shapes(selection.slide, &selection.all())?;
                return commit(session, edit, None);
            }
            Input::Move { motion, .. } => match motion {
                Motion::Left | Motion::WordLeft => (-step, 0),
                Motion::Right | Motion::WordRight => (step, 0),
                Motion::Up => (0, -step),
                Motion::Down => (0, step),
                _ => return browse(session, &input, editable),
            },
            _ => return Ok(()),
        };
        if !editable {
            return Ok(());
        }
        let frame = shape.frame.offset(dx, dy);
        let edit = place_shapes(session.model(), &selection, frame)?;
        commit(session, edit, Some(self.burst))
    }

    /// Каретка в конец текста. У таблицы — в первую ячейку.
    fn edit_at_end(&mut self, session: &mut SlidesSession, shape: &Shape) {
        let slide = session.selection().slide;
        let place = TextPlace {
            cell: shape.table.as_ref().map(|_| (0, 0)),
            ..(slide, shape.id).into()
        };
        if let Ok(whole) = session.model().whole(place) {
            self.settle();
            session.select(place.selection(Some(TextSpan::caret(whole.head))));
        }
    }

    fn text_input(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        input: Input,
        place: Place,
        editable: bool,
    ) -> Result<(), EditError> {
        if let Input::Move { motion, extend } = input {
            self.settle();
            self.travel(ui, kit, session, motion, extend, place);
            return Ok(());
        }
        if !editable {
            return Ok(());
        }
        self.goal = None;
        match input {
            Input::Text(text) => self.replace_selection(ui, kit, session, &text, true),
            Input::Commit(text) => self.replace_selection(ui, kit, session, &text, false),
            Input::Preedit(text) => {
                self.preedit = text;
                Ok(())
            }
            Input::Enter { shift } => {
                let symbol = if shift { LINE_BREAK } else { '\n' };
                self.settle();
                self.replace_selection(ui, kit, session, &symbol.to_string(), false)
            }
            Input::Tab { back } => self.tab(ui, kit, session, back),
            Input::Backspace { word } => self.erase(ui, kit, session, word, true),
            Input::Delete { word } => self.erase(ui, kit, session, word, false),
            Input::Move { .. } | Input::Escape => Ok(()),
        }
    }

    /// Tab ходит по ячейкам таблицы, а в начале абзаца меняет уровень списка.
    fn tab(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        back: bool,
    ) -> Result<(), EditError> {
        self.settle();
        let selection = session.selection().clone();
        let (Some(place), Some(span)) = (selection.place(), selection.text) else {
            return Ok(());
        };
        if let Some(cell) = selection.cell {
            return self.next_cell(session, place, cell, back);
        }
        let is_at_start = span.start().offset == 0;
        if !is_at_start && !back {
            return self.replace_selection(ui, kit, session, "\t", false);
        }
        let edit = session.model().reshape(place, &span, |line| {
            let level = line.level.saturating_add_signed(if back { -1 } else { 1 });
            line.level = level.min(8);
            if line.margin.is_some()
                && let Some(bullet) = line.bullet.clone().flatten()
            {
                line.set_bullet(Some(bullet));
            }
        })?;
        commit(session, edit, None)
    }

    fn next_cell(
        &mut self,
        session: &mut SlidesSession,
        place: TextPlace,
        (row, column): (usize, usize),
        back: bool,
    ) -> Result<(), EditError> {
        let shape = session.model().shape(place.slide, place.shape)?;
        let Some(table) = &shape.table else {
            return Ok(());
        };
        let open: Vec<(usize, usize)> = (0..table.rows.len())
            .flat_map(|row| (0..table.widths.len()).map(move |column| (row, column)))
            .filter(|at| table.cell(*at).is_some_and(|cell| !cell.is_covered))
            .collect();
        let at = open.iter().position(|cell| *cell == (row, column));
        let next = match (at, back) {
            (Some(at), true) => at.checked_sub(1).and_then(|at| open.get(at)),
            (Some(at), false) => open.get(at + 1),
            (None, _) => None,
        };
        let cell = match next {
            Some(cell) => *cell,
            None if back => return Ok(()),
            None => {
                // За последней ячейкой появляется новая строка.
                let count = table.rows.len();
                let edit = session
                    .model()
                    .insert_row(place.slide, place.shape, count)?;
                commit(session, edit, None)?;
                (count, 0)
            }
        };
        let place = TextPlace {
            cell: Some(cell),
            ..place
        };
        let whole = session.model().whole(place)?;
        session.select(place.selection(Some(whole)));
        Ok(())
    }

    fn replace_selection(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        text: &str,
        is_typing: bool,
    ) -> Result<(), EditError> {
        self.preedit.clear();
        let selection = session.selection().clone();
        let (Some(place), Some(span)) = (selection.place(), selection.text) else {
            return Ok(());
        };
        if !span.is_caret() {
            self.settle();
        }
        let model = session.model();
        let edit = model.replace_span(place, &span, text)?;
        let edit = fit(ui.ctx(), &mut kit.fonts, model, edit);
        commit(session, edit, is_typing.then_some(self.burst))?;
        // Слово с пробелом после него — один шаг отмены.
        if !is_typing || text.ends_with(char::is_whitespace) {
            self.settle();
        }
        Ok(())
    }

    /// Удаление выделения, символа или слова в сторону `back`.
    fn erase(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        word: bool,
        back: bool,
    ) -> Result<(), EditError> {
        let selection = session.selection().clone();
        let (Some(place), Some(mut span)) = (selection.place(), selection.text) else {
            return Ok(());
        };
        let model = session.model();
        let paragraphs = model.paragraphs(place)?;
        if span.is_caret() {
            let Caret { paragraph, offset } = span.head;
            let text = paragraphs.get(paragraph).map(|text| text.text());
            let text = text.unwrap_or_default();
            let edge = match (back, word) {
                (true, true) => ro_text::previous_word(&text, offset),
                (true, false) => ro_text::previous_symbol(&text, offset),
                (false, true) => ro_text::next_word(&text, offset),
                (false, false) => ro_text::next_symbol(&text, offset),
            };
            span.anchor = Caret::new(paragraph, edge);
            if edge == offset {
                // На краю абзаца удаляется перевод строки.
                span.anchor = match back {
                    true if paragraph > 0 => {
                        Caret::new(paragraph - 1, paragraphs[paragraph - 1].len())
                    }
                    false if paragraph + 1 < paragraphs.len() => Caret::new(paragraph + 1, 0),
                    _ => return Ok(()),
                };
            }
        }
        let mut edit: SlidesTransaction = model.replace_span(place, &span, "")?;
        edit.label = ro_i18n::Phrase::new("Удаление", "Delete");
        let edit = fit(ui.ctx(), &mut kit.fonts, model, edit);
        commit(session, edit, Some(u64::MAX - self.burst))
    }

    fn travel(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        motion: Motion,
        extend: bool,
        place: Place,
    ) {
        let selection = session.selection().clone();
        let (Some(own), Some(span)) = (selection.place(), selection.text) else {
            return;
        };
        let deck = session.model();
        let paragraphs = deck.paragraphs(own).unwrap_or_default();
        let Caret { paragraph, offset } = span.head;
        let Some(text) = paragraphs.get(paragraph).map(|text| text.text()) else {
            return;
        };
        let collapses = !extend && !span.is_caret();
        let last = paragraphs.len() - 1;
        let before = || match paragraph.checked_sub(1) {
            Some(previous) => Caret::new(previous, paragraphs[previous].len()),
            None => Caret::new(paragraph, 0),
        };
        let after = || match paragraph < last {
            true => Caret::new(paragraph + 1, 0),
            false => Caret::new(paragraph, text.len()),
        };
        if !matches!(motion, Motion::Up | Motion::Down) {
            self.goal = None;
        }
        let at = |offset: usize| Caret::new(paragraph, offset);
        let head = match motion {
            Motion::Left if collapses => span.start(),
            Motion::Right if collapses => span.end(),
            Motion::Left | Motion::WordLeft if offset == 0 => before(),
            Motion::Right | Motion::WordRight if offset == text.len() => after(),
            Motion::Left => at(ro_text::previous_symbol(&text, offset)),
            Motion::Right => at(ro_text::next_symbol(&text, offset)),
            Motion::WordLeft => at(ro_text::previous_word(&text, offset)),
            Motion::WordRight => at(ro_text::next_word(&text, offset)),
            Motion::Start | Motion::PageUp => Caret::default(),
            Motion::End | Motion::PageDown => Caret::new(last, paragraphs[last].len()),
            Motion::Up | Motion::Down | Motion::LineStart | Motion::LineEnd => {
                let field = field(ui.ctx(), &mut kit.fonts, deck, &selection, place);
                let Some(body) = field.map(|field| field.body) else {
                    return;
                };
                let symbol = ro_text::char_at(&text, offset);
                if matches!(motion, Motion::LineStart | Motion::LineEnd) {
                    let galley = &body.lines[paragraph].galley;
                    let symbol = caret::row_edge(galley, symbol, motion == Motion::LineEnd);
                    at(ro_text::byte_at(&text, symbol))
                } else {
                    let left = body
                        .caret(paragraph, symbol)
                        .map_or(0.0, |rect| rect.left());
                    let x = *self.goal.get_or_insert(left / place.scale) * place.scale;
                    let down = motion == Motion::Down;
                    match body.vertical(paragraph, symbol, x, down) {
                        Some((next, symbol)) => {
                            let text = paragraphs[next].text();
                            Caret::new(next, ro_text::byte_at(&text, symbol))
                        }
                        None if !extend && selection.cell.is_some() => {
                            self.leave_cell(session, own, down);
                            return;
                        }
                        None if down => at(text.len()),
                        None => at(0),
                    }
                }
            }
        };
        let span = match extend {
            true => TextSpan { head, ..span },
            false => TextSpan::caret(head),
        };
        session.select(own.selection(Some(span)));
    }

    /// Стрелка из крайней строки переводит в соседнюю ячейку столбца.
    fn leave_cell(&mut self, session: &mut SlidesSession, place: TextPlace, down: bool) {
        let shape = session.model().shape(place.slide, place.shape);
        let table = shape.ok().and_then(|shape| shape.table.as_ref());
        let (Some(table), Some((row, column))) = (table, place.cell) else {
            return;
        };
        let next = match down {
            true => row + 1,
            false => row.wrapping_sub(1),
        };
        let is_open = |cell: &ro_slides::Cell| !cell.is_covered;
        if table.cell((next, column)).is_some_and(is_open) {
            let place = TextPlace {
                cell: Some((next, column)),
                ..place
            };
            let whole = session.model().whole(place).unwrap_or_default();
            let caret = if down { Caret::default() } else { whole.head };
            session.select(place.selection(Some(TextSpan::caret(caret))));
        }
    }
}

/// Без выделенной фигуры клавиши листают слайды.
fn browse(session: &mut SlidesSession, input: &Input, editable: bool) -> Result<(), EditError> {
    let slide = session.selection().slide;
    // Среди образцов и макетов клавиши ходят так же, как среди слайдов.
    let all: Vec<SlideId> = match slide.is_page() {
        true => session.model().pages(),
        false => session
            .model()
            .slides
            .iter()
            .map(|slide| slide.id)
            .collect(),
    };
    let count = all.len();
    let index = all.iter().position(|id| *id == slide).unwrap_or(0);
    let next = match input {
        Input::Tab { back } => {
            next_shape(session, *back);
            return Ok(());
        }
        Input::Move { motion, .. } => match motion {
            Motion::Up | Motion::Left | Motion::PageUp => index.saturating_sub(1),
            Motion::Down | Motion::Right | Motion::PageDown => index + 1,
            Motion::Start | Motion::LineStart => 0,
            Motion::End | Motion::LineEnd => count.saturating_sub(1),
            _ => return Ok(()),
        },
        Input::Delete { .. } | Input::Backspace { .. } if editable && count > 0 => {
            let edit = match slide.is_page() {
                true => session.model().remove_layout(slide)?,
                false => session.model().remove_slide(slide)?,
            };
            return commit(session, edit, None);
        }
        _ => return Ok(()),
    };
    if let Some(id) = all.get(next) {
        session.select(Selection::slide(*id));
    }
    Ok(())
}

fn next_shape(session: &mut SlidesSession, back: bool) {
    let chosen = session.selection().shape;
    let Some(slide) = current(session) else {
        return;
    };
    let count = slide.shapes.len();
    if count == 0 {
        return;
    }
    let at = slide
        .shapes
        .iter()
        .position(|shape| Some(shape.id) == chosen);
    let next = match (at, back) {
        (Some(at), true) => (at + count - 1) % count,
        (Some(at), false) => (at + 1) % count,
        (None, true) => count - 1,
        (None, false) => 0,
    };
    let next = Selection::shape(slide.id, slide.shapes[next].id);
    session.select(next);
}
