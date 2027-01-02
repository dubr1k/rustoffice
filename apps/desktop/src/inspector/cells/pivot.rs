//! Сводная таблица, в которой стоит активная ячейка: поля, итоги и вид.

use crate::buttons::pill;
use egui::{ComboBox, RichText, Ui};
use ro_i18n::{Language, Localize as _};
use ro_session::{DocumentId, Revision};
use ro_sheets::charts::ChartKind;
use ro_sheets::{
    DatePart, PivotBase, PivotEdit, PivotField, PivotForm, PivotId, PivotNeighbour, PivotShow,
    PivotSource, PivotTable, PivotTotal, PivotValue, PivotValueSpec, SheetsSession, Workbook,
};
use ro_shell::actions::{Action, CellAction, ChartAction};
use ro_view_kit::Kit;

use super::{analysis, pivot_field, pivot_join};
use crate::inspector::heading;
use crate::request::Request;

#[derive(Default)]
pub struct Panel {
    key: Option<(DocumentId, Revision, PivotId)>,
    name: String,
    field: pivot_field::State,
    /// Что стоит в пустых итогах.
    blank: String,
    /// Имя группы, которую собирают.
    group: String,
    formula: Formula,
}

/// Вычисляемое поле, которое сейчас набирают.
#[derive(Default)]
struct Formula {
    name: String,
    text: String,
    problem: Option<String>,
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
    (panel, analysis): (&mut Panel, &mut analysis::Panel),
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
        panel.blank = own.captions.blank.clone().unwrap_or_default();
        panel.key = Some(key);
    }
    heading(ui, language.pick("Сводная таблица", "Pivot table"));
    if let Some(reason) = own.lock {
        let text = RichText::new(reason.get(language)).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
        if own.cube.is_some() {
            if ui
                .button(language.pick("Построить такую же", "Build the same one"))
                .clicked()
            {
                analysis.copy_pivot(session, own.id, output);
            }
            analysis.pivot_answer(ui, kit, session, output);
        }
        return;
    }
    let is_apart = own.source == PivotSource::Outside;
    if is_apart {
        let text = language.pick(
            "Источника данных в книге нет. Сводная строится по копии из файла.",
            "The data source is not in this workbook. The saved copy is used.",
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    }
    let is_model = own.source == PivotSource::Model;
    if is_model {
        analysis.pivot_answer(ui, kit, session, output);
    }
    let mut edits = Vec::new();
    let label = ui.label(language.pick("Имя сводной", "Pivot table name"));
    let field = ui.add(ro_view_kit::singleline(&mut panel.name).desired_width(f32::INFINITY));
    if field.labelled_by(label.id).lost_focus() && panel.name.trim() != own.name {
        edits.push(PivotEdit::Rename(panel.name.trim().to_owned()));
    }
    ui.horizontal_wrapped(|ui| {
        let refresh = egui::Button::new(language.pick("Обновить", "Refresh"));
        if ui.add_enabled(!is_apart, refresh).clicked() {
            edits.push(PivotEdit::Refresh);
        }
        if ui.button(language.pick("Диаграмма", "Chart")).clicked() {
            let action = ChartAction::Add(ChartKind::Column);
            output.push(Request::Commit(Action::Chart(action)));
        }
        if !is_model {
            ui.menu_button(language.pick("Срез", "Slicer"), |ui| {
                for (index, field) in own.fields.iter().enumerate() {
                    if ui.button(field.title()).clicked() {
                        let action = CellAction::AddSlicer(own.id, index);
                        output.push(Request::Commit(action.into()));
                        ui.close();
                    }
                }
            });
        }
        if ui.button(language.pick("Удалить", "Remove")).clicked() {
            let action = CellAction::RemovePivot(own.id);
            output.push(Request::Commit(action.into()));
        }
    });
    fields(ui, language, book, own, &mut edits);
    values(ui, language, (book, own), &mut edits);
    if !is_model {
        calculated(ui, kit, own, &mut panel.formula, &mut edits);
    }
    let area = session.selection().range();
    pivot_join::show(ui, kit, (own, area), &mut panel.group, &mut edits);
    pivot_field::show(ui, kit, (book, own), &mut panel.field, &mut edits);
    look(ui, language, own, &mut panel.blank, &mut edits);
    if is_model {
        analysis.edit_pivot(session, own.id, edits, output);
        return;
    }
    for edit in edits {
        let action = CellAction::Pivot(own.id, edit);
        output.push(Request::Commit(action.into()));
    }
}

/// Кнопка со знаком и подсказкой.
fn sign(ui: &mut Ui, text: &str, hint: &str, is_enabled: bool) -> bool {
    let button = ui.add_enabled(is_enabled, pill(text));
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, is_enabled, hint));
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
    let mut group = "";
    for (index, field) in own.fields.iter().enumerate() {
        if own.source == PivotSource::Model {
            // Поля модели идут по таблицам, меры стоят последними.
            let table = field.name.rsplit_once('[').map_or("", |(table, _)| table);
            let table = match field.is_measure {
                true => language.pick("Меры модели", "Model measures"),
                false => table,
            };
            if table != group {
                ui.label(RichText::new(table).strong());
                group = table;
            }
        }
        let known = Axis::of(own, index);
        let mut chosen = known;
        ui.horizontal_wrapped(|ui| {
            let label = ui.add(egui::Label::new(field.title()).truncate());
            if field.is_measure {
                label.on_hover_text(language.pick("Мера модели", "Model measure"));
            } else if let Some(formula) = own.formula_of(index, language) {
                label.on_hover_text(formula);
            } else {
                let list = ComboBox::from_id_salt(("pivot axis", index))
                    .selected_text(chosen.title(language))
                    .show_ui(ui, |ui| {
                        for axis in Axis::ALL {
                            ui.selectable_value(&mut chosen, axis, axis.title(language));
                        }
                    });
                list.response.labelled_by(label.id);
            }
            if field.is_date && field.group.is_none() && own.source != PivotSource::Model {
                groups(ui, language, own, index, edits);
            }
            let hint = language.pick("Добавить в значения", "Add to values");
            if !field.is_derived() && sign(ui, "Σ", &format!("{hint}: {}", field.title()), true) {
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

/// Вычисляемые поля: формула над суммами других полей.
fn calculated(
    ui: &mut Ui,
    kit: &Kit,
    own: &PivotTable,
    form: &mut Formula,
    edits: &mut Vec<PivotEdit>,
) {
    let language = kit.language;
    let title = language.pick("Вычисляемые поля", "Calculated fields");
    egui::CollapsingHeader::new(title)
        .id_salt("pivot formulas")
        .show(ui, |ui| {
            for (index, field) in own.fields.iter().enumerate() {
                let Some(formula) = own.formula_of(index, language) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    let hint = language.pick("Убрать поле", "Remove the field");
                    if sign(ui, "×", &format!("{hint}: {}", field.name), true) {
                        edits.push(PivotEdit::Formula {
                            name: field.name.clone(),
                            formula: None,
                            language,
                        });
                    }
                    let text = format!("{} {formula}", field.name);
                    let label = egui::Label::new(text)
                        .truncate()
                        .sense(egui::Sense::click());
                    let hint = language.pick("Нажмите, чтобы изменить", "Click to change");
                    if ui.add(label).on_hover_text(hint).clicked() {
                        form.name.clone_from(&field.name);
                        form.text = formula;
                    }
                });
            }
            let label = ui.label(language.pick("Имя поля", "Field name"));
            ui.add(ro_view_kit::singleline(&mut form.name).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            let label = ui.label(language.pick("Формула поля", "Field formula"));
            let hint = language.pick("=Сумма*0,2", "=Amount*0.2");
            ui.add(
                ro_view_kit::singleline(&mut form.text)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
            ui.small(language.pick(
                "Имя поля означает его сумму. Имя с пробелами пишите в апострофах.",
                "A field name means its sum. Put a name with spaces in apostrophes.",
            ));
            let is_ready = !form.name.trim().is_empty() && !form.text.trim().is_empty();
            let title = language.pick("Сохранить поле", "Save the field");
            if ui.add_enabled(is_ready, egui::Button::new(title)).clicked() {
                match own.check_formula(&form.name, &form.text, language) {
                    Ok(()) => {
                        edits.push(PivotEdit::Formula {
                            name: form.name.trim().to_owned(),
                            formula: Some(form.text.clone()),
                            language,
                        });
                        *form = Formula::default();
                    }
                    Err(error) => form.problem = Some(error.localize(language)),
                }
            }
            if let Some(problem) = &form.problem {
                ui.label(RichText::new(problem).color(kit.colors.error));
            }
        });
}

/// Части столбца с датами: от годов до секунд.
fn groups(
    ui: &mut Ui,
    language: Language,
    own: &PivotTable,
    field: usize,
    edits: &mut Vec<PivotEdit>,
) {
    let known = own.parts_of(field);
    ui.menu_button(language.pick("Группы", "Groups"), |ui| {
        for part in DatePart::ALL {
            let mut is_on = known.contains(&part);
            if ui
                .checkbox(&mut is_on, part.title().get(language))
                .changed()
            {
                let mut parts = known.clone();
                match is_on {
                    true => parts.push(part),
                    false => parts.retain(|own| *own != part),
                }
                edits.push(PivotEdit::Group { field, parts });
            }
        }
    })
    .response
    .on_hover_text(language.pick(
        "Свести даты по годам, месяцам, дням или времени",
        "Summarize the dates by years, months, days or time",
    ));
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

fn values(
    ui: &mut Ui,
    language: Language,
    (book, own): (&Workbook, &PivotTable),
    edits: &mut Vec<PivotEdit>,
) {
    if own.values.is_empty() {
        return;
    }
    ui.label(RichText::new(language.pick("Значения", "Values")).weak());
    if own.values.len() > 1 {
        let mut is_on = own.values_on_rows;
        let text = language.pick("Друг под другом", "One below another");
        if ui.checkbox(&mut is_on, text).changed() {
            edits.push(PivotEdit::ValuesOnRows(is_on));
        }
    }
    for (index, value) in own.values.iter().enumerate() {
        let mut new = value.clone();
        let mut is_gone = false;
        ui.horizontal(|ui| {
            is_gone = sign(ui, "×", language.pick("Убрать", "Remove"), true);
            ui.add(egui::Label::new(&value.name).truncate());
        });
        ui.horizontal_wrapped(|ui| {
            let is_measure = own
                .fields
                .get(value.field)
                .is_some_and(|own| own.is_measure);
            if !is_measure {
                ComboBox::from_id_salt(("pivot total", index))
                    .selected_text(value.total.title().get(language))
                    .show_ui(ui, |ui| {
                        for total in PivotTotal::ALL {
                            let title = total.title().get(language);
                            ui.selectable_value(&mut new.total, total, title);
                        }
                    });
            }
            ComboBox::from_id_salt(("pivot show", index))
                .selected_text(value.show.title().get(language))
                .show_ui(ui, |ui| {
                    for show in PivotShow::ALL {
                        ui.selectable_value(&mut new.show, show, show.title().get(language));
                    }
                });
        });
        if new.show.needs_base() {
            base(ui, (book, own), index, &mut new, language);
        }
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

/// Поле и группа, с которыми сравнивается значение.
fn base(
    ui: &mut Ui,
    (book, own): (&Workbook, &PivotTable),
    index: usize,
    value: &mut PivotValue,
    language: Language,
) {
    let axes = own.rows.iter().chain(&own.columns);
    let fields: Vec<&PivotField> = axes.map(|field| &own.fields[*field]).collect();
    let Some(first) = fields.first() else {
        value.show = PivotShow::Value;
        return;
    };
    let chosen = value.base.get_or_insert_with(|| PivotBase {
        field: first.name.clone(),
        item: PivotNeighbour::Previous,
    });
    let current = fields.iter().find(|own| own.name == chosen.field);
    let current = *current.unwrap_or(first);
    chosen.field.clone_from(&current.name);
    ui.horizontal_wrapped(|ui| {
        let list = ComboBox::from_id_salt(("pivot base", index))
            .selected_text(current.title())
            .show_ui(ui, |ui| {
                for field in &fields {
                    let name = field.name.clone();
                    if ui
                        .selectable_value(&mut chosen.field, name, field.title())
                        .changed()
                    {
                        chosen.item = PivotNeighbour::Previous;
                    }
                }
            });
        list.response.on_hover_text(language.pick("Поле", "Field"));
        if !value.show.needs_item() {
            return;
        }
        let near = [
            (
                PivotNeighbour::Previous,
                language.pick("предыдущее", "previous"),
            ),
            (PivotNeighbour::Next, language.pick("следующее", "next")),
        ];
        let named = near.iter().find(|(own, _)| *own == chosen.item);
        let shown = match (&chosen.item, named) {
            (_, Some((_, title))) => (*title).to_owned(),
            (PivotNeighbour::Item(wanted), _) => {
                let item = current.items.iter().find(|own| own.value == *wanted);
                item.map_or_else(String::new, |item| book.pivot_item(current, item))
            }
            _ => String::new(),
        };
        let list = ComboBox::from_id_salt(("pivot base item", index))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (own, title) in near {
                    ui.selectable_value(&mut chosen.item, own, title);
                }
                /// Дальше список листать неудобно.
                const MAX_ITEMS: usize = 200;
                let items = current.items.iter().filter(|own| !own.is_empty);
                for item in items.take(MAX_ITEMS) {
                    let title = book.pivot_item(current, item);
                    let own = PivotNeighbour::Item(item.value.clone());
                    ui.selectable_value(&mut chosen.item, own, title);
                }
            });
        let hint = language.pick("С чем сравнить", "Compare with");
        list.response.on_hover_text(hint);
    });
}

/// Имя, составленное приложением, следует за функцией. Своё остаётся.
fn rename(own: &PivotTable, language: Language, old: &PivotValue, new: &mut PivotValue) {
    let name = |total: PivotTotal| own.value_name(new.field, total, language);
    let wanted = name(new.total);
    let is_free = own.values.iter().all(|value| value.name != wanted);
    if old.total != new.total && old.name == name(old.total) && is_free {
        new.name = wanted;
    }
}

fn look(
    ui: &mut Ui,
    language: Language,
    own: &PivotTable,
    blank: &mut String,
    edits: &mut Vec<PivotEdit>,
) {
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
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(language.pick("В пустых итогах", "Empty totals show"));
        let text = ro_view_kit::singleline(blank)
            .hint_text("0")
            .desired_width(56.0);
        let field = ui.add(text).labelled_by(label.id);
        let known = own.captions.blank.as_deref().unwrap_or_default();
        if field.lost_focus() && blank.trim() != known {
            edits.push(PivotEdit::Blank(Some(blank.trim().to_owned())));
        }
    });
    let has_groups = own.form == PivotForm::Tabular && own.rows.len() > 1;
    let has_heads = own.columns.len() + usize::from(own.splits_columns()) > 1;
    let mut is_on = own.merges_labels;
    let text = language.pick("Объединять подписи", "Merge the labels");
    if (is_on || has_groups || has_heads) && ui.checkbox(&mut is_on, text).changed() {
        edits.push(PivotEdit::MergeLabels(is_on));
    }
    // Остальное видно, только когда на строках несколько полей.
    if let [outer, _, ..] = own.rows.as_slice() {
        let outer = &own.fields[*outer];
        let mut is_on = outer.subtotal_below;
        let text = language.pick("Итоги под группами", "Subtotals below the groups");
        if own.form != PivotForm::Tabular && ui.checkbox(&mut is_on, text).changed() {
            edits.push(PivotEdit::SubtotalsBelow(is_on));
        }
        let mut is_on = outer.repeats_label;
        let text = language.pick("Повторять подписи групп", "Repeat the group labels");
        if own.form != PivotForm::Compact && ui.checkbox(&mut is_on, text).changed() {
            edits.push(PivotEdit::RepeatLabels(is_on));
        }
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
