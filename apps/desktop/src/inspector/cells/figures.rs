//! Фигуры листа: переход, вид, текст и удаление.

use crate::buttons::pill;
use egui::Ui;
use ro_calc::CellKey;
use ro_sheets::figures::Art;
use ro_sheets::{FigureEdit, FigureId, SheetsSession};
use ro_shell::Jump;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use crate::inspector::{diagram, figure, heading};
use crate::request::Request;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    picked: Option<FigureId>,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    let book = session.model();
    let sheet = session.selection().sheet;
    let figures = book.figures(sheet);
    if figures.is_empty() {
        return;
    }
    heading(ui, l.pick("Фигуры листа", "Shapes on the sheet"));
    let is_only = figures.len() == 1;
    for own in figures {
        if picked.is_some_and(|id| id != own.id) {
            continue;
        }
        ui.push_id(("figure", session.id(), own.id.0), |ui| {
            let mut commit = |edit| {
                output.push(Request::Commit(CellAction::Figure(own.id, edit).into()));
            };
            let mut jump = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(&own.name);
                let cell = own.cell();
                let hint = l.pick("Показать на листе", "Show on the sheet");
                if ui.link(cell.to_string()).on_hover_text(hint).clicked() {
                    jump = Some(Jump::Cell(CellKey::new(sheet, cell)));
                }
                if ui.add(pill(l.pick("Удалить", "Delete"))).clicked() {
                    commit(FigureEdit::Remove);
                }
            });
            if picked.is_none() && !is_only {
                output.extend(jump.map(Request::Jump));
                return;
            }
            match &own.art {
                Art::Figure(known) => {
                    if let Some(change) = figure::show(ui, kit, &book.scheme, known) {
                        commit(FigureEdit::Change(Box::new(change)));
                    }
                }
                Art::Diagram(known) => {
                    if let Some(change) = diagram::show(ui, kit, &book.scheme, known) {
                        commit(FigureEdit::Change(Box::new(change)));
                    }
                }
                Art::Group(_) => {
                    ui.weak(l.pick(
                        "Группу можно двигать, растягивать и удалять.",
                        "A group can be moved, resized and deleted.",
                    ));
                }
            }
            let title = l.pick("Описание для незрячих", "Alt text");
            let known = own.description.as_str();
            if let Some(text) = crate::inspector::chart::settled(ui, "description", title, known) {
                commit(FigureEdit::Describe(text));
            }
            output.extend(jump.map(Request::Jump));
        });
        ui.add_space(6.0);
    }
    if picked.is_none() && !is_only {
        ui.weak(l.pick(
            "Чтобы изменить фигуру, выберите её на листе.",
            "Select a shape on the sheet to change it.",
        ));
    }
}
