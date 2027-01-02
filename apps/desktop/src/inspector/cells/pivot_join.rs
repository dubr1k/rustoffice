//! Ручные группы сводной: выделенные подписи собираются в одну группу.

use egui::Ui;
use ro_calc::{Range, Value};
use ro_i18n::tr;
use ro_sheets::{PivotEdit, PivotGroup, PivotSource, PivotTable};
use ro_view_kit::Kit;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    (own, area): (&PivotTable, Range),
    name: &mut String,
    edits: &mut Vec<PivotEdit>,
) {
    let language = kit.language;
    if own.source == PivotSource::Model {
        return;
    }
    let Some((index, chosen)) = own.labels_in(area) else {
        return;
    };
    let field = &own.fields[index];
    let is_manual = field.group.as_ref().is_some_and(PivotGroup::is_manual);
    let is_plain = field.group.is_none() && !field.is_date && field.formula.is_none();
    if !is_manual && !is_plain {
        return;
    }
    let items = || -> Vec<Value> {
        let items = chosen.iter().filter_map(|at| field.items.get(*at));
        items.map(|own| own.value.clone()).collect()
    };
    let title = language.pick(
        "Группа из выделенных подписей",
        "Group of the selected labels",
    );
    let label = ui.label(title);
    let is_group = |own: &Value| {
        let group = field.group.as_ref();
        group.is_some_and(|group| group.gathers(own))
    };
    let has_group = items().iter().any(is_group);
    if chosen.len() < 2 && !has_group {
        ui.small(language.pick(
            "Выделите в сводной несколько подписей одного поля.",
            "Select several labels of one field in the pivot table.",
        ));
        return;
    }
    let hint = language.pick("Имя группы", "Group name");
    let edit = ro_view_kit::singleline(name)
        .hint_text(hint)
        .desired_width(f32::INFINITY);
    ui.add(edit).labelled_by(label.id);
    ui.horizontal_wrapped(|ui| {
        let typed = name.trim().to_owned();
        let title = match chosen.len() {
            1 => language.pick("Переименовать", "Rename").to_owned(),
            count => tr!(language, "Сгруппировать: {count}", "Group: {count}"),
        };
        let is_ready = chosen.len() > 1 || !typed.is_empty();
        if ui.add_enabled(is_ready, egui::Button::new(title)).clicked() {
            edits.push(PivotEdit::Join {
                field: index,
                items: items(),
                name: (!typed.is_empty()).then_some(typed),
            });
            name.clear();
        }
        let title = language.pick("Разгруппировать", "Ungroup");
        if has_group && ui.button(title).clicked() {
            edits.push(PivotEdit::Release {
                field: index,
                items: items(),
            });
        }
    });
}
