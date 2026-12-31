//! Клавиши сетки, пока ячейка не правится.

use egui::{Event, ImeEvent, Key, Modifiers, Ui};
use ro_calc::{Cell, CellKey};
use ro_i18n::Language;
use ro_sheets::{EditError, Selection, SheetsSession};

use crate::edit::Edit;
use crate::picture::ObjectId;
use crate::view::{SheetsView, commit};

impl SheetsView {
    pub(crate) fn keys(
        &mut self,
        ui: &Ui,
        session: &mut SheetsSession,
        language: Language,
        editable: bool,
    ) -> Result<(), EditError> {
        if self.choice_keys(ui, session, language)? {
            return Ok(());
        }
        let events = ui.input(|input| input.events.clone());
        for event in events {
            if self.edit.is_some() {
                break;
            }
            match event {
                Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) if editable => {
                    self.cancel_composition();
                    if let Some(ObjectId::Figure(id)) = self.picked.take()
                        && !text.chars().any(char::is_control)
                        && self.write_in(session, id, Some(&text))
                    {
                        break;
                    }
                    if !text.is_empty() && !text.chars().any(char::is_control) {
                        session.model().check_cell(session.selection().key())?;
                        self.edit = Some(Edit::typed(session.selection().key(), text));
                    }
                }
                // Поле открываем при подтверждении. Кандидат и результат
                // могут прийти в одном кадре, пока поля ещё нет.
                Event::Ime(ImeEvent::Preedit { text, .. }) if editable => {
                    self.preedit = text;
                }
                Event::PointerButton { pressed: true, .. } => self.cancel_composition(),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    self.cancel_composition();
                    self.key(session, key, modifiers, language, editable)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn key(
        &mut self,
        session: &mut SheetsSession,
        key: Key,
        modifiers: Modifiers,
        language: Language,
        editable: bool,
    ) -> Result<(), EditError> {
        let picked = self.picked.take();
        if let Some(id) = picked.filter(|id| id.is_in(session.model())) {
            match key {
                Key::Delete | Key::Backspace if editable => {
                    return self.remove_object(session, id);
                }
                Key::Escape => return Ok(()),
                Key::F2 | Key::Enter if editable => {
                    if let ObjectId::Figure(id) = id
                        && self.write_in(session, id, None)
                    {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        let selection = *session.selection();
        let step = match key {
            Key::F2 if editable => {
                session.model().check_cell(session.selection().key())?;
                self.edit = Some(Edit::existing(session, language));
                return Ok(());
            }
            Key::ArrowDown if modifiers.alt && editable => {
                self.open_choices(session, language);
                return Ok(());
            }
            Key::Delete | Key::Backspace if editable => {
                let transaction = session
                    .model()
                    .clear_ranges(&selection, &self.multi.previous);
                return commit(session, transaction);
            }
            Key::Escape => {
                self.multi.reset();
                session.select(Selection::cell(selection.key()));
                return Ok(());
            }
            Key::Tab => Step::Cells(0, if modifiers.shift { -1 } else { 1 }),
            Key::Enter if !modifiers.command => {
                Step::Cells(if modifiers.shift { -1 } else { 1 }, 0)
            }
            Key::ArrowUp => arrow(modifiers, -1, 0),
            Key::ArrowDown => arrow(modifiers, 1, 0),
            Key::ArrowLeft => arrow(modifiers, 0, -1),
            Key::ArrowRight => arrow(modifiers, 0, 1),
            Key::PageUp => Step::Cells(-self.screen_rows(), 0),
            Key::PageDown => Step::Cells(self.screen_rows(), 0),
            Key::Home if modifiers.command => Step::To(Cell::default()),
            Key::Home => Step::Column(0),
            Key::End if modifiers.command => {
                let sheet = session.model().book.sheet(selection.sheet);
                Step::To(sheet.map(|sheet| sheet.extent()).unwrap_or_default())
            }
            _ => return Ok(()),
        };
        // Enter и Tab не расширяют выделение, Shift у них меняет направление.
        let extend = modifiers.shift && !matches!(key, Key::Enter | Key::Tab);
        self.step(session, step, extend);
        Ok(())
    }

    fn screen_rows(&self) -> i64 {
        let spans = self.rows.spans();
        let last = spans.last().map_or(1, |span| span.indices.len());
        (last as i64 - 2).max(1)
    }

    pub(crate) fn step(&mut self, session: &mut SheetsSession, step: Step, extend: bool) {
        let selection = *session.selection();
        let from = if extend {
            selection.anchor
        } else {
            selection.active
        };
        let book = session.model();
        let target = match step {
            Step::To(cell) => cell,
            Step::Column(column) => Cell::new(from.row, column),
            Step::Edge(down, right) => {
                book.data_edge(CellKey::new(selection.sheet, from), down, right)
            }
            Step::Cells(down, right) => {
                let merged = book.layout(selection.sheet);
                let merged = merged.and_then(|layout| layout.merged_at(from));
                let (start, end) = merged.map_or((from, from), |range| (range.start, range.end));
                let shift = |start: u32, end: u32, by: i64, count: u32| {
                    let base = if by > 0 { end } else { start };
                    let target = i64::from(base) + by;
                    target.clamp(0, i64::from(count) - 1) as u32
                };
                let row = match down {
                    0 => from.row,
                    _ => shift(start.row, end.row, down, self.rows.axis.count()),
                };
                let column = match right {
                    0 => from.column,
                    _ => shift(start.column, end.column, right, self.columns.axis.count()),
                };
                Cell::new(
                    self.rows.visible_from(row, down >= 0),
                    self.columns.visible_from(column, right >= 0),
                )
            }
        };
        let next = match extend {
            true => Selection {
                anchor: target,
                ..selection
            },
            false => Selection::cell(CellKey::new(selection.sheet, target)),
        };
        session.select(next);
        if extend {
            self.multi.track(session);
        } else {
            self.multi.reset();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    Cells(i64, i64),
    /// До границы данных в эту сторону.
    Edge(i64, i64),
    Column(u32),
    To(Cell),
}

fn arrow(modifiers: Modifiers, down: i64, right: i64) -> Step {
    match modifiers.command {
        true => Step::Edge(down, right),
        false => Step::Cells(down, right),
    }
}
