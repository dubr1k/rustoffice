//! Сводная таблица, в которой стоит активная ячейка: поля, итоги и вид.

use crate::buttons::pill;
use egui::{ComboBox, RichText, Ui};
use ro_i18n::Language;
use ro_session::{DocumentId, Revision};
use ro_sheets::charts::ChartKind;
use ro_sheets::{
    PivotEdit, PivotForm, PivotId, PivotShow, PivotTable, PivotTotal, PivotValue, PivotValueSpec,
    SheetsSession, Workbook,
};
use ro_shell::actions::{Action, CellAction, ChartAction};
use ro_view_kit::Kit;

use super::pivot_field;
use crate::inspector::heading;
use crate::request::Request;

#[derive(Default)]
pub struct Panel {
    key: Option<(DocumentId, Revision, PivotId)>,
    name: String,
    field: pivot_field::State,
}

/// Ось, на которой стоит поле.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    None,
    Rows,
    Columns,
    Pages,
}

impl Axis {
    const ALL: [Self; 4] = [Self::None, Self::Rows, Self::Columns, Self::Pages];

    fn title(self, language: Language) -> &'static str {
        match self {
            Self::None => language.pick("Не показывать", "Not shown"),
            Self::Rows => language.pick("Строки", "Rows"),
            Self::Columns => language.pick("Столбцы", "Columns"),
            Self::Pages => language.pick("Фильтр", "Filter"),
        }
    }

    fn of(pivot: &PivotTable, field: usize) -> Self {
        if pivot.rows.contains(&field) {
            Self::Rows
        } else if pivot.columns.contains(&field) {
            Self::Columns
        } else if pivot.pages.contains(&field) {
            Self::Pages
        } else {
            Self::None
        }
    }
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, cell) = (session.model(), session.selection().key());
    let Some(own) = book.pivot_at(cell) else {
        return;
    };
    let key = (session.id(), session.revision(), own.id);
    if panel.key != Some(key) {
        panel.name.clone_from(&own.name);
        panel.key = Some(key);
    }
    heading(ui, language.pick("Сводная таблица", "Pivot table"));
    if let Some(reason) = own.lock {
        let text = RichText::new(reason.get(language)).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
        return;
    }
    let mut edits = Vec::new();
    let label = ui.label(language.pick("Имя сводной", "Pivot table name"));
    let field = ui.add(ro_view_kit::singleline(&mut panel.name).desired_width(f32::INFINITY));
    if field.labelled_by(label.id).lost_focus() && panel.name.trim() != own.name {
        edits.push(PivotEdit::Rename(panel.name.trim().to_owned()));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(language.pick("Обновить", "Refresh")).clicked() {
            edits.push(PivotEdit::Refresh);
        }
        if ui.button(language.pick("Диаграмма", "Chart")).clicked() {
            let action = ChartAction::Add(ChartKind::Column);
            output.push(Request::Commit(Action::Chart(action)));
        }
        ui.menu_button(language.pick("Срез", "Slicer"), |ui| {
            for (index, field) in own.fields.iter().enumerate() {
                if ui.button(field.title()).clicked() {
                    let action = CellAction::AddSlicer(own.id, index);
                    output.push(Request::Commit(action.into()));
                    ui.close();
                }
            }
        });
        if ui.button(language.pick("Удалить", "Remove")).clicked() {
            let action = CellAction::RemovePivot(own.id);
            output.push(Request::Commit(action.into()));
        }
    });
    fields(ui, language, book, own, &mut edits);
    values(ui, language, own, &mut edits);
    pivot_field::show(ui, kit, (book, own), &mut panel.field, &mut edits);
    look(ui, language, own, &mut edits);
    for edit in edits {
        let action = CellAction::Pivot(own.id, edit);
        output.push(Request::Commit(action.into()));
    }
}

/// Кнопка со знаком и подсказкой.
fn sign(ui: &mut Ui, text: &str, hint: &str, is_enabled: bool) -> bool {
    let button = ui.add_enabled(is_enabled, pill(text));
    button.on_hover_text(hint).clicked()
}

fn fields(
    ui: &mut Ui,
    language: Language,
    book: &Workbook,
    own: &PivotTable,
    edits: &mut Vec<PivotEdit>,
) {
    ui.label(RichText::new(language.pick("Поля", "Fields")).weak());
    for (index, field) in own.fields.iter().enumerate() {
        let known = Axis::of(own, index);
        let mut chosen = known;
        ui.horizontal_wrapped(|ui| {
            let label = ui.add(egui::Label::new(field.title()).truncate());
            let list = ComboBox::from_id_salt(("pivot axis", index))
                .selected_text(chosen.title(language))
                .show_ui(ui, |ui| {
                    for axis in Axis::ALL {
                        ui.selectable_value(&mut chosen, axis, axis.title(language));
                    }
                });
            list.response.labelled_by(label.id);
            let hint = language.pick("Добавить в значения", "Add to values");
            if sign(ui, "Σ", hint, true) {
                let spec = PivotValueSpec {
                    field: field.name.clone(),
                    ..PivotValueSpec::default()
                };
                if let Ok(value) = book.pivot_value(own, &spec) {
                    let mut values = own.values.clone();
                    values.push(value);
                    edits.push(PivotEdit::Values(values));
                }
            }
        });
        if chosen != known {
            edits.push(place(own, index, chosen));
        }
    }
    for (axis, order) in [
        (Axis::Rows, &own.rows),
        (Axis::Columns, &own.columns),
        (Axis::Pages, &own.pages),
    ] {
        if order.len() < 2 {
            continue;
        }
        ui.label(RichText::new(axis.title(language)).weak());
        for (at, field) in order.iter().enumerate() {
            ui.horizontal(|ui| {
                let up = language.pick("Выше", "Move up");
                let down = language.pick("Ниже", "Move down");
                let moved = match (
                    sign(ui, "↑", up, at > 0),
                    sign(ui, "↓", down, at + 1 < order.len()),
                ) {
                    (true, _) => Some(at - 1),
                    (_, true) => Some(at + 1),
                    _ => None,
                };
                ui.add(egui::Label::new(own.fields[*field].title()).truncate());
                if let Some(to) = moved {
                    let mut order = order.clone();
                    order.swap(at, to);
                    edits.push(axes(own, axis, order));
                }
            });
        }
    }
}

/// Правка, после которой на оси стоит этот список полей.
fn axes(own: &PivotTable, axis: Axis, order: Vec<usize>) -> PivotEdit {
    let list = |this: Axis, known: &Vec<usize>| match this == axis {
        true => order.clone(),
        false => known.clone(),
    };
    PivotEdit::Axes {
        rows: list(Axis::Rows, &own.rows),
        columns: list(Axis::Columns, &own.columns),
        pages: list(Axis::Pages, &own.pages),
    }
}

fn place(own: &PivotTable, field: usize, axis: Axis) -> PivotEdit {
    let list = |this: Axis, known: &Vec<usize>| {
        let mut output: Vec<usize> = known.iter().copied().filter(|own| *own != field).collect();
        if this == axis {
            output.push(field);
        }
        output
    };
    PivotEdit::Axes {
        rows: list(Axis::Rows, &own.rows),
        columns: list(Axis::Columns, &own.columns),
        pages: list(Axis::Pages, &own.pages),
    }
}

fn values(ui: &mut Ui, language: Language, own: &PivotTable, edits: &mut Vec<PivotEdit>) {
    if own.values.is_empty() {
        return;
    }
    ui.label(RichText::new(language.pick("Значения", "Values")).weak());
    for (index, value) in own.values.iter().enumerate() {
        let mut new = value.clone();
        let mut is_gone = false;
        ui.horizontal(|ui| {
            is_gone = sign(ui, "×", language.pick("Убрать", "Remove"), true);
            ui.add(egui::Label::new(&value.name).truncate());
        });
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt(("pivot total", index))
                .selected_text(value.total.title().get(language))
                .show_ui(ui, |ui| {
                    for total in PivotTotal::ALL {
                        let title = total.title().get(language);
                        ui.selectable_value(&mut new.total, total, title);
                    }
                });
            ComboBox::from_id_salt(("pivot show", index))
                .selected_text(value.show.title().get(language))
                .show_ui(ui, |ui| {
                    for show in PivotShow::ALL {
                        ui.selectable_value(&mut new.show, show, show.title().get(language));
                    }
                });
        });
        if is_gone || new != *value {
            let mut values: Vec<PivotValue> = own.values.clone();
            if is_gone {
                values.remove(index);
            } else {
                rename(own, language, value, &mut new);
                values[index] = new;
            }
            edits.push(PivotEdit::Values(values));
        }
    }
}

/// Имя, составленное приложением, следует за функцией. Своё остаётся.
fn rename(own: &PivotTable, language: Language, old: &PivotValue, new: &mut PivotValue) {
    let Some(field) = own.fields.get(new.field) else {
        return;
    };
    let name = |total: PivotTotal| {
        let title = total.title().get(language);
        let of = language.pick("по полю", "of");
        format!("{title} {of} {}", field.name)
    };
    let wanted = name(new.total);
    let is_free = own.values.iter().all(|value| value.name != wanted);
    if old.total != new.total && old.name == name(old.total) && is_free {
        new.name = wanted;
    }
}

fn look(ui: &mut Ui, language: Language, own: &PivotTable, edits: &mut Vec<PivotEdit>) {
    let title = |form: PivotForm| match form {
        PivotForm::Compact => language.pick("Сжатая", "Compact"),
        PivotForm::Outline => language.pick("Структура", "Outline"),
        PivotForm::Tabular => language.pick("Табличная", "Tabular"),
    };
    let label = ui.label(language.pick("Форма", "Layout"));
    let mut form = own.form;
    let list = ComboBox::from_id_salt("pivot form")
        .selected_text(title(form))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for known in [PivotForm::Compact, PivotForm::Outline, PivotForm::Tabular] {
                ui.selectable_value(&mut form, known, title(known));
            }
        });
    list.response.labelled_by(label.id);
    if form != own.form {
        edits.push(PivotEdit::Form(form));
    }
    let mut is_on = own.row_totals;
    let text = language.pick("Общий итог справа", "Grand total on the right");
    if ui.checkbox(&mut is_on, text).changed() {
        edits.push(PivotEdit::RowTotals(is_on));
    }
    let mut is_on = own.column_totals;
    let text = language.pick("Общий итог снизу", "Grand total at the bottom");
    if ui.checkbox(&mut is_on, text).changed() {
        edits.push(PivotEdit::ColumnTotals(is_on));
    }
    style(ui, language, own, edits);
}

fn style(ui: &mut Ui, language: Language, own: &PivotTable, edits: &mut Vec<PivotEdit>) {
    const COUNT: u32 = 28;
    let none = language.pick("Без стиля", "No style");
    let title = |name: &str| {
        let short = name.strip_prefix("PivotStyle").unwrap_or(name);
        let kinds = [
            ("Light", language.pick("Светлый", "Light")),
            ("Medium", language.pick("Средний", "Medium")),
            ("Dark", language.pick("Тёмный", "Dark")),
        ];
        let mut known = kinds
            .into_iter()
            .filter_map(|(kind, title)| Some(format!("{title} {}", short.strip_prefix(kind)?)));
        known.next().unwrap_or_else(|| short.to_owned())
    };
    let label = ui.label(language.pick("Стиль", "Style"));
    let current = own.style.as_deref();
    let list = ComboBox::from_id_salt("pivot style")
        .selected_text(current.map_or(none.to_owned(), title))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), none).clicked() && current.is_some() {
                edits.push(PivotEdit::Style(None));
            }
            for kind in ["Light", "Medium", "Dark"] {
                for number in 1..=COUNT {
                    let name = format!("PivotStyle{kind}{number}");
                    let is_on = current == Some(name.as_str());
                    if ui.selectable_label(is_on, title(&name)).clicked() && !is_on {
                        edits.push(PivotEdit::Style(Some(name)));
                    }
                }
            }
        });
    list.response.labelled_by(label.id);
}
