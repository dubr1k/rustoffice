//! Защита ячеек, листа и структуры книги.

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use ro_calc::SheetId;
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_sheets::{SheetProtection, SheetRight, SheetsSession};
use ro_shell::actions::{CellAction, ProtectionAction};
use ro_view_kit::Kit;

use crate::inspector::heading;
use crate::request::Request;

#[derive(Default)]
pub(super) struct Panel {
    /// Для какого листа набраны пароль и разрешения.
    place: Option<(DocumentId, SheetId)>,
    sheet: String,
    book: String,
    /// Что останется разрешённым сверх выделения ячеек.
    rights: BTreeSet<SheetRight>,
    pub wants_focus: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, sheet) = (session.model(), session.selection().sheet);
    // Пароль одного листа не должен попасть в другой.
    if panel.place != Some((session.id(), sheet)) {
        *panel = Panel {
            place: Some((session.id(), sheet)),
            wants_focus: panel.wants_focus,
            ..Panel::default()
        };
    }
    let mut run = |action: ProtectionAction| {
        output.push(Request::Commit(CellAction::Protection(action).into()));
    };
    heading(ui, language.pick("Защита", "Protection"));
    let known = book.protection(sheet);
    if known.is_none() {
        cells(ui, language, session, &mut run);
    }
    let title = language.pick("Пароль листа", "Sheet password");
    match known {
        Some(own) => {
            let text = language.pick("Лист защищён", "The sheet is protected");
            ui.label(RichText::new(text).strong().color(kit.colors.warning));
            let rights = own.rights.iter().map(|right| right.label().get(language));
            let rights: Vec<&str> = rights.collect();
            let allowed = language.pick("Разрешено:", "Allowed:");
            if !rights.is_empty() {
                let text = format!("{allowed} {}", rights.join(", "));
                ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
            }
            let entered = own.lock.is_some()
                && password(ui, &mut panel.sheet, title, "", &mut panel.wants_focus);
            let button = ui.button(language.pick("Снять защиту листа", "Unprotect sheet"));
            focus(&button, &mut panel.wants_focus);
            if button.clicked() || entered {
                run(ProtectionAction::Unprotect(std::mem::take(
                    &mut panel.sheet,
                )));
            }
        }
        None => {
            let title_rights =
                language.pick("Разрешить на защищённом листе", "Allow when protected");
            ui.collapsing(title_rights, |ui| {
                for right in SheetRight::ALL {
                    if SheetProtection::usual_rights().contains(&right) {
                        continue;
                    }
                    let mut is_on = panel.rights.contains(&right);
                    if ui
                        .checkbox(&mut is_on, right.label().get(language))
                        .changed()
                    {
                        match is_on {
                            true => panel.rights.insert(right),
                            false => panel.rights.remove(&right),
                        };
                    }
                }
            });
            let hint = language.pick("Пароль, если нужен", "Password, if needed");
            let entered = password(ui, &mut panel.sheet, title, hint, &mut panel.wants_focus);
            let button = ui.button(language.pick("Защитить лист", "Protect sheet"));
            if button.clicked() || entered {
                let mut rights = SheetProtection::usual_rights();
                rights.extend(panel.rights.iter().copied());
                run(ProtectionAction::Protect(
                    rights,
                    std::mem::take(&mut panel.sheet),
                ));
            }
        }
    }
    ui.add_space(6.0);
    structure(ui, kit, session, &mut panel.book, &mut run);
    let note = language.pick(
        "Пароль не шифрует файл, а только мешает случайной правке.",
        "The password does not encrypt the file, it only prevents accidental edits.",
    );
    ui.add(egui::Label::new(RichText::new(note).small().weak()).wrap());
}

/// Свойства выделенных ячеек. Они действуют, пока лист защищён.
fn cells(
    ui: &mut Ui,
    language: Language,
    session: &SheetsSession,
    run: &mut dyn FnMut(ProtectionAction),
) {
    let format = session.model().format(session.selection().key());
    let hint = language.pick(
        "Действует, пока лист защищён",
        "Takes effect while the sheet is protected",
    );
    let mut is_locked = format.is_locked;
    let title = language.pick("Закрывать ячейки от правки", "Lock the cells");
    let check = ui.checkbox(&mut is_locked, title).on_hover_text(hint);
    if check.changed() {
        run(ProtectionAction::Lock(is_locked));
    }
    let mut is_hidden = format.hides_formula;
    let title = language.pick("Скрывать формулы", "Hide the formulas");
    let check = ui.checkbox(&mut is_hidden, title).on_hover_text(hint);
    if check.changed() {
        run(ProtectionAction::HideFormulas(is_hidden));
    }
}

fn structure(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    text: &mut String,
    run: &mut dyn FnMut(ProtectionAction),
) {
    let language = kit.language;
    let known = session.model().protection.as_ref();
    let title = language.pick("Пароль структуры книги", "Workbook structure password");
    let hint = language.pick("Пароль, если нужен", "Password, if needed");
    let needs_password = known.is_none_or(|own| own.lock.is_some());
    let entered = needs_password && password(ui, text, title, hint, &mut false);
    let hover = language.pick(
        "Запрещает добавлять, удалять, переименовывать, скрывать и переставлять листы",
        "Forbids adding, deleting, renaming, hiding and moving sheets",
    );
    let (name, action): (_, fn(String) -> ProtectionAction) = match known {
        Some(_) => (
            language.pick("Снять защиту структуры", "Unprotect structure"),
            ProtectionAction::UnprotectStructure,
        ),
        None => (
            language.pick("Защитить структуру книги", "Protect workbook structure"),
            ProtectionAction::ProtectStructure,
        ),
    };
    if ui.button(name).on_hover_text(hover).clicked() || entered {
        run(action(std::mem::take(text)));
    }
}

fn focus(field: &egui::Response, wants_focus: &mut bool) {
    if std::mem::take(wants_focus) {
        field.request_focus();
        field.scroll_to_me(None);
    }
}

/// Поле пароля. Возвращает, что в нём нажали Enter.
fn password(
    ui: &mut Ui,
    text: &mut String,
    title: &str,
    hint: &str,
    wants_focus: &mut bool,
) -> bool {
    let label = ui.label(title);
    let field = ro_view_kit::singleline(text)
        .password(true)
        .hint_text(hint)
        .desired_width(f32::INFINITY);
    let field = ui.add(field).labelled_by(label.id);
    focus(&field, wants_focus);
    let is_empty = text.is_empty();
    field.lost_focus() && !is_empty && ui.input(|input| input.key_pressed(egui::Key::Enter))
}
