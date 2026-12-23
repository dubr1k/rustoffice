//! Рисунки листа: описание, переход и удаление.

use egui::{TextEdit, Ui};
use ro_calc::CellKey;
use ro_sheets::{PictureEdit, SheetPicture, SheetsSession};
use ro_shell::Jump;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use crate::inspector::heading;
use crate::request::Request;

pub(super) fn show(ui: &mut Ui, kit: &Kit, session: &SheetsSession, output: &mut Vec<Request>) {
    let language = kit.language;
    let sheet = session.selection().sheet;
    let pictures = session.model().pictures(sheet);
    if pictures.is_empty() {
        return;
    }
    heading(ui, language.pick("Рисунки листа", "Pictures on the sheet"));
    for own in pictures {
        ui.push_id(("picture", session.id(), own.id.0), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&own.name);
                let cell = own.cell();
                let hint = language.pick("Показать на листе", "Show on the sheet");
                if ui.link(cell.to_string()).on_hover_text(hint).clicked() {
                    let key = CellKey::new(sheet, cell);
                    output.push(Request::Jump(Jump::Cell(key)));
                }
                if ui
                    .small_button(language.pick("Удалить", "Delete"))
                    .clicked()
                {
                    let action = CellAction::Picture(own.id, PictureEdit::Remove);
                    output.push(Request::Commit(action.into()));
                }
            });
            description(ui, kit, own, output);
        });
        ui.add_space(6.0);
    }
}

/// Описание для программ чтения с экрана. Записывается в конце набора.
fn description(ui: &mut Ui, kit: &Kit, own: &SheetPicture, output: &mut Vec<Request>) {
    let id = ui.scope_id().with("description");
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| own.description.clone());
    let hint = kit.language.pick(
        "Описание для незрячих: что изображено",
        "Alt text: what is shown",
    );
    let field = TextEdit::multiline(&mut text)
        .id(id.with("field"))
        .hint_text(hint)
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    let field = ui.add(field);
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, hint);
        info.label = Some(format!("{}. {hint}", own.name));
        info
    });
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    if field.lost_focus() && text != own.description {
        let action = CellAction::Picture(own.id, PictureEdit::Describe(text));
        output.push(Request::Commit(action.into()));
    }
}
