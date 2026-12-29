//! Вид списка, уровень пункта и начало нумерации.

use egui::{ComboBox, DragValue, RichText, Ui};
use ro_i18n::Language;
use ro_shell::{Action, ListKind};
use ro_writer::{ListEdit, ListPreset, Paragraph, WriterSession};

use super::{grid, heading};
use crate::request::Request;

pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    session: &WriterSession,
    paragraph: &Paragraph,
    output: &mut Vec<Request>,
) {
    let document = session.model();
    let none = language.pick("Нет", "None");
    let edit = |edit: ListEdit| Request::from(Action::Listing(edit));
    let mut is_removed = false;
    heading(ui, language.pick("Список", "List"));
    grid(ui, "list", |ui| {
        ui.label(RichText::new(language.pick("Вид", "Kind")).weak());
        let current = document.list_preset(paragraph);
        let name = match (current, &paragraph.list) {
            (Some(preset), _) => preset.sample(),
            (None, Some(_)) => language.pick("Свой", "Custom").to_owned(),
            (None, None) => none.to_owned(),
        };
        ComboBox::from_id_salt("list kind")
            .width(150.0)
            .selected_text(name)
            .show_ui(ui, |ui| {
                let is_off = paragraph.list.is_none();
                is_removed = ui.selectable_label(is_off, none).clicked() && !is_off;
                for preset in ListPreset::ALL {
                    let is_on = current == Some(preset);
                    if ui.selectable_label(is_on, preset.sample()).clicked() && !is_on {
                        output.push(edit(ListEdit::Set(preset)));
                    }
                }
            })
            .response
            .accessible_name(language.pick("Вид списка", "List style"));
        ui.end_row();
        let Some(mark) = &paragraph.list else {
            return;
        };
        ui.label(RichText::new(language.pick("Уровень", "Level")).weak());
        ui.horizontal(|ui| {
            let levels = document.numbering.lists.get(&mark.list);
            let last = levels.map_or(0, |list| list.levels.len().saturating_sub(1));
            let is_first = mark.level == 0;
            let promote = language.pick("Повысить уровень", "Decrease level");
            if ui
                .add_enabled(!is_first, egui::Button::new("−"))
                .accessible_name(promote)
                .on_hover_text(promote)
                .clicked()
            {
                output.push(edit(ListEdit::Shift(-1)));
            }
            ui.label((mark.level + 1).to_string());
            let demote = language.pick("Понизить уровень", "Increase level");
            if ui
                .add_enabled(usize::from(mark.level) < last, egui::Button::new("+"))
                .accessible_name(demote)
                .on_hover_text(demote)
                .clicked()
            {
                output.push(edit(ListEdit::Shift(1)));
            }
        });
        ui.end_row();
        if let Some(number) = document.list_number(paragraph) {
            ui.label(RichText::new(language.pick("Номер", "Number")).weak());
            let mut value = number;
            let field = DragValue::new(&mut value)
                .update_while_editing(false)
                .range(0..=32_767)
                .speed(0.1);
            let field = ui
                .add(field)
                .accessible_name(language.pick("Начать с номера", "Start numbering at"));
            let field = field.on_hover_text(language.pick(
                "С этого номера начнётся новая нумерация",
                "Numbering starts anew from this number",
            ));
            if (field.drag_stopped() || field.lost_focus()) && value != number {
                output.push(Request::Commit(Action::Listing(ListEdit::Restart(value))));
            }
            ui.end_row();
        }
    });
    if is_removed {
        output.push(Action::List(ListKind::None).into());
    }
}
