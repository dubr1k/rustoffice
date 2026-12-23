//! Положение текста и границы ячеек.

use egui::Ui;
use ro_sheets::{SheetsSession, VerticalAlign};
use ro_shell::Action;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use super::heading;
use crate::borders;
use crate::request::Request;

pub(super) fn show(ui: &mut Ui, kit: &Kit, session: &SheetsSession, output: &mut Vec<Request>) {
    let language = kit.language;
    let format = session.model().format(session.selection().key());
    let mut run = |action: CellAction| output.push(Action::from(action).into());
    heading(ui, language.pick("Положение текста", "Text position"));
    ui.horizontal(|ui| {
        for (align, name) in [
            (VerticalAlign::Top, language.pick("Сверху", "Top")),
            (
                VerticalAlign::Center,
                language.pick("По середине", "Middle"),
            ),
            (VerticalAlign::Bottom, language.pick("Снизу", "Bottom")),
        ] {
            let is_on = format.vertical == align;
            if ui.selectable_label(is_on, name).clicked() && !is_on {
                run(CellAction::Vertical(align));
            }
        }
    });
    let mut wrap = format.wrap;
    let label = language.pick("Переносить текст", "Wrap text");
    if ui.checkbox(&mut wrap, label).changed() {
        run(CellAction::Wrap);
    }
    heading(ui, language.pick("Границы", "Borders"));
    borders::picker(ui, kit);
    let line = borders::current(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        for (name, sides, line) in borders::choices(language, line) {
            if ui.small_button(name).clicked() {
                run(CellAction::Borders { sides, line });
            }
        }
    });
}
