//! Проверка данных выделенных ячеек: действующее правило и его форма.

use crate::buttons::pill;
use egui::{Label, RichText, Ui};
use ro_calc::{CellKey, SheetId};
use ro_i18n::Localize;
use ro_session::DocumentId;
use ro_sheets::SheetsSession;
use ro_shell::actions::{CellAction, ValidationAction};
use ro_shell::{Action, Jump};
use ro_view_kit::Kit;

use super::form::{Form, Step};
use super::heading;
use crate::request::Request;

/// Столько ячеек просматривает поиск неподходящих.
const MAX_FOUND: usize = 10_000;

#[derive(Default)]
pub struct Panel {
    form: Option<Form>,
    /// Ошибка формы или ответ поиска, вместе с местом, к которому относится.
    note: Option<((DocumentId, SheetId), String, bool)>,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    state: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, selection) = (session.model(), session.selection());
    let (sheet, area) = (selection.sheet, selection.range());
    let home = (session.id(), sheet);
    heading(ui, language.pick("Проверка данных", "Data validation"));
    if state.form.as_ref().is_some_and(|form| form.home != home) {
        state.form = None;
    }
    if state.note.as_ref().is_some_and(|(at, _, _)| *at != home) {
        state.note = None;
    }
    if let Some(form) = &mut state.form {
        match form.show(ui, kit) {
            Step::Edit => {}
            Step::Cancel => {
                state.form = None;
                state.note = None;
            }
            Step::Save => {
                let index = form.index;
                let built = form.build(language, book.book.environment.now);
                let built = built.and_then(|own| {
                    match index {
                        Some(index) => book.replace_validation(sheet, index, own.clone()),
                        None => book.set_validation(sheet, own.clone()),
                    }?;
                    Ok(match index {
                        Some(index) => ValidationAction::Replace(index, Box::new(own)),
                        None => ValidationAction::Set(Box::new(own)),
                    })
                });
                match built {
                    Ok(action) => {
                        send(output, action);
                        state.form = None;
                        state.note = None;
                    }
                    Err(error) => state.note = Some((home, error.localize(language), true)),
                }
            }
        }
    } else {
        let known = book.validations(sheet);
        let mut touched = known
            .iter()
            .enumerate()
            .filter(|(_, own)| own.touches(area));
        let mut opened = None;
        for (index, own) in touched.by_ref().take(4) {
            ui.push_id(("validation", index), |ui| {
                ui.add(Label::new(own.describe(language)).wrap());
                let place = RichText::new(own.area()).weak().small();
                ui.add(Label::new(place).truncate());
                if !own.is_foreign() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(pill(language.pick("Изменить", "Edit"))).clicked() {
                            opened = Some(Form::edit(home, index, own, language));
                        }
                        let title = language.pick("Удалить", "Delete");
                        if ui.add(pill(title)).clicked() {
                            send(output, ValidationAction::Remove(index));
                        }
                    });
                }
            });
        }
        if touched.next().is_some() {
            ui.weak("…");
        }
        ui.horizontal_wrapped(|ui| {
            let title = language.pick("Новая проверка", "New validation");
            if ui.button(title).clicked() {
                opened = Some(Form::new(home, area));
            }
            let mut removable = known.iter().filter(|own| own.touches(area));
            if removable.any(|own| !own.is_foreign())
                && ui
                    .button(language.pick("Снять с выделения", "Clear from selection"))
                    .clicked()
            {
                send(output, ValidationAction::Clear);
            }
            if !known.is_empty() {
                let title = language.pick("Найти неподходящие", "Find invalid values");
                if ui.button(title).clicked() {
                    let cells = book.invalid_cells(sheet, None, MAX_FOUND, language);
                    let place = |cell: ro_calc::Cell| (cell.row, cell.column);
                    let current = place(selection.active);
                    // Повторный щелчок ведёт к следующей ячейке.
                    let next = cells.iter().find(|cell| place(**cell) > current);
                    let text = match cells.len() {
                        0 => language
                            .pick("Все значения подходят", "All values match")
                            .to_owned(),
                        count => format!(
                            "{}: {count}",
                            language.pick("Неподходящих значений", "Invalid values")
                        ),
                    };
                    state.note = Some((home, text, false));
                    if let Some(cell) = next.or(cells.first()) {
                        let key = CellKey::new(sheet, *cell);
                        output.push(Request::Jump(Jump::Cell(key)));
                    }
                }
            }
        });
        if opened.is_some() {
            state.form = opened;
            state.note = None;
        }
    }
    if let Some((_, text, is_error)) = &state.note {
        let mut text = RichText::new(text);
        if *is_error {
            text = text.color(kit.colors.error);
        }
        ui.add(Label::new(text).wrap());
    }
}

fn send(output: &mut Vec<Request>, action: ValidationAction) {
    output.push(Action::from(CellAction::Validation(action)).into());
}
