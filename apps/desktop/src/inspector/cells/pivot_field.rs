//! Одно поле сводной: порядок, итоги групп и отбор значений.

use egui::{ComboBox, PopupCloseBehavior, RichText, ScrollArea, Ui};
use ro_calc::Value;
use ro_i18n::Language;
use ro_sheets::{
    GroupBy, PivotEdit, PivotField, PivotGroup, PivotItem, PivotOrder, PivotRule, PivotSource,
    PivotTable, PivotTotal, Workbook,
};
use ro_view_kit::Kit;

use super::pivot_rule;

/// Больше значений разом в списке не нужно: остальные находит поиск.
const MAX_SHOWN: usize = 200;

#[derive(Default)]
pub(super) struct State {
    /// Имя выбранного поля.
    name: String,
    search: String,
    rule: pivot_rule::Draft,
    /// Ширина диапазона, которую набирают.
    step: String,
    /// Условие, с которого начат набор: новое приходит и от отмены.
    known: Option<PivotRule>,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    (book, own): (&Workbook, &PivotTable),
    state: &mut State,
    edits: &mut Vec<PivotEdit>,
) {
    let language = kit.language;
    let axes = [&own.rows, &own.columns, &own.pages];
    let placed: Vec<usize> = axes.into_iter().flatten().copied().collect();
    let Some(first) = placed.first().copied() else {
        return;
    };
    let known = placed
        .iter()
        .find(|field| own.fields[**field].name == state.name);
    let mut index = known.copied().unwrap_or(first);
    let label = ui.label(language.pick("Настройки поля", "Field settings"));
    let list = ComboBox::from_id_salt("pivot field")
        .selected_text(own.fields[index].title())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for field in &placed {
                ui.selectable_value(&mut index, *field, own.fields[*field].title());
            }
        });
    list.response.labelled_by(label.id);
    let field = &own.fields[index];
    if state.name != field.name {
        state.name.clone_from(&field.name);
        state.search.clear();
        state.known = None;
        state.step = step_of(field, language);
        state.rule = pivot_rule::Draft::default();
    }
    if !own.pages.contains(&index) {
        order(ui, language, own, index, edits);
        let is_outer = [&own.rows, &own.columns].into_iter().any(|axis| {
            axis.iter()
                .position(|own| *own == index)
                .is_some_and(|at| at + 1 < axis.len())
        });
        let mut is_on = field.has_subtotal;
        let text = language.pick("Итоги групп", "Subtotals");
        if is_outer && ui.checkbox(&mut is_on, text).changed() {
            edits.push(PivotEdit::Subtotal(index, is_on));
        }
        if is_outer && field.has_subtotal && own.source != PivotSource::Model {
            totals(ui, language, field, index, edits);
        }
    }
    ranges(ui, language, own, index, &mut state.step, edits);
    if !own.pages.contains(&index) {
        if state.known != field.rule {
            state.known.clone_from(&field.rule);
            state.rule = pivot_rule::Draft::of(field.rule.as_ref(), language);
        }
        pivot_rule::show(ui, kit, (book, own), index, &mut state.rule, edits);
    }
    items(ui, language, (book, field), index, &mut state.search, edits);
}

/// Ширина диапазонов поля, если они есть.
fn step_of(field: &PivotField, language: Language) -> String {
    match field.group.as_ref().map(|own| &own.by) {
        Some(GroupBy::Numbers(steps)) => {
            let text = steps.step.to_string();
            text.replace('.', language.pick(",", "."))
        }
        _ => String::new(),
    }
}

/// Складывает числа поля в диапазоны одной ширины, а даты — по несколько дней.
fn ranges(
    ui: &mut Ui,
    language: Language,
    own: &PivotTable,
    index: usize,
    text: &mut String,
    edits: &mut Vec<PivotEdit>,
) {
    let field = &own.fields[index];
    let is_number = |item: &PivotItem| matches!(item.value, Value::Number(_) | Value::Blank);
    let is_known = match &field.group {
        Some(group) => matches!(group.by, GroupBy::Numbers(_)),
        None if field.is_date => own.parts_of(index).is_empty(),
        None => !field.items.is_empty() && field.items.iter().all(is_number),
    };
    let is_date = field.is_date || field.group.as_ref().is_some_and(PivotGroup::is_days);
    if !is_known || own.source == PivotSource::Model {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(match is_date {
            true => language.pick("Дней в группе", "Days in a group"),
            false => language.pick("Диапазоны по", "Ranges of"),
        });
        ui.add(
            ro_view_kit::singleline(text)
                .hint_text(if is_date { "7" } else { "10" })
                .desired_width(56.0),
        )
        .labelled_by(label.id);
        let step = text.trim().replace(',', ".").parse::<f64>();
        let step = step.ok().filter(|own| match is_date {
            true => *own >= 2.0 && own.fract() == 0.0,
            false => *own > 0.0,
        });
        let title = language.pick("Сложить", "Group");
        let button = ui.add_enabled(step.is_some(), egui::Button::new(title));
        if button.clicked() {
            edits.push(PivotEdit::Ranges {
                field: index,
                steps: step.map(|step| (None, None, step)),
            });
        }
        let title = language.pick("Снять", "Ungroup");
        if field.group.is_some() && ui.button(title).clicked() {
            text.clear();
            edits.push(PivotEdit::Ranges {
                field: index,
                steps: None,
            });
        }
    });
}

/// Функции итогов групп. Без выбора итог считается так же, как значение.
fn totals(
    ui: &mut Ui,
    language: Language,
    field: &PivotField,
    index: usize,
    edits: &mut Vec<PivotEdit>,
) {
    let titles: Vec<&str> = field
        .subtotals
        .iter()
        .map(|own| own.title().get(language))
        .collect();
    let shown = match titles.is_empty() {
        true => language
            .pick("Как у значения", "Same as the value")
            .to_owned(),
        false => titles.join(", "),
    };
    let label = ui.label(language.pick("Функции итогов", "Subtotal functions"));
    let list = ComboBox::from_id_salt("pivot subtotals")
        .selected_text(shown)
        .width(ui.available_width())
        .truncate()
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            for total in PivotTotal::ALL {
                let mut is_on = field.subtotals.contains(&total);
                let title = total.title().get(language);
                if ui.checkbox(&mut is_on, title).changed() {
                    let mut totals = field.subtotals.clone();
                    match is_on {
                        true => totals.push(total),
                        false => totals.retain(|own| *own != total),
                    }
                    edits.push(PivotEdit::Subtotals {
                        field: index,
                        totals,
                    });
                }
            }
        });
    list.response.labelled_by(label.id);
}

fn order(
    ui: &mut Ui,
    language: Language,
    own: &PivotTable,
    field: usize,
    edits: &mut Vec<PivotEdit>,
) {
    let mut choices = vec![
        (
            PivotOrder::Ascending,
            language.pick("По возрастанию", "Ascending").to_owned(),
        ),
        (
            PivotOrder::Descending,
            language.pick("По убыванию", "Descending").to_owned(),
        ),
        (
            PivotOrder::Manual,
            language.pick("Как в файле", "As in the file").to_owned(),
        ),
    ];
    for (index, value) in own.values.iter().enumerate() {
        for (descending, sign) in [(false, "↑"), (true, "↓")] {
            let order = PivotOrder::ByValue {
                value: index,
                descending,
            };
            choices.push((order, format!("{} {sign}", value.name)));
        }
    }
    let known = own.fields[field].order;
    let mut chosen = known;
    let mut shown = choices.iter().filter(|(order, _)| *order == known);
    let shown = shown
        .next()
        .map_or("", |(_, title)| title.as_str())
        .to_owned();
    let label = ui.label(language.pick("Порядок", "Order"));
    let list = ComboBox::from_id_salt("pivot order")
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for (order, title) in choices {
                ui.selectable_value(&mut chosen, order, title);
            }
        });
    list.response.labelled_by(label.id);
    if chosen != known {
        edits.push(PivotEdit::Order {
            field,
            order: chosen,
        });
    }
}

fn items(
    ui: &mut Ui,
    language: Language,
    (book, field): (&Workbook, &PivotField),
    index: usize,
    search: &mut String,
    edits: &mut Vec<PivotEdit>,
) {
    let mut hide = |hidden: Vec<usize>| {
        edits.push(PivotEdit::Hide {
            field: index,
            hidden,
        });
    };
    let title = language.pick("Значения поля", "Field items");
    ui.label(RichText::new(title).weak());
    let hint = language.pick("Найти значение", "Find an item");
    ui.add(
        ro_view_kit::singleline(search)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
    let wanted = search.trim().to_lowercase();
    // Месяцы и годы без записей в списке только мешают.
    let is_idle = |item: &PivotItem| field.group.is_some() && item.is_empty && !item.is_hidden;
    let all = field.items.iter().enumerate();
    let mut found = all
        .filter(|(_, item)| !is_idle(item))
        .map(|(at, item)| (at, book.pivot_item(field, item)))
        .filter(|(_, title)| title.to_lowercase().contains(&wanted));
    let shown: Vec<(usize, String)> = found.by_ref().take(MAX_SHOWN).collect();
    let has_more = found.next().is_some();
    let hidden = || -> Vec<usize> {
        let all = field.items.iter().enumerate();
        all.filter(|(_, item)| item.is_hidden)
            .map(|(at, _)| at)
            .collect()
    };
    ui.horizontal_wrapped(|ui| {
        let is_filtered = field.is_filtered();
        let all = egui::Button::new(language.pick("Все", "All"));
        if ui.add_enabled(is_filtered, all).clicked() {
            hide(Vec::new());
        }
        let only = egui::Button::new(language.pick("Только найденные", "Only found"));
        let is_ready = !wanted.is_empty() && !shown.is_empty() && !has_more;
        if ui.add_enabled(is_ready, only).clicked() {
            let is_out = |at: &usize| shown.iter().all(|(own, _)| own != at);
            hide((0..field.items.len()).filter(is_out).collect());
        }
    });
    let area = ScrollArea::vertical()
        .id_salt("pivot items")
        .max_height(200.0)
        // Иначе у нижнего края панели видны две строки из многих.
        .min_scrolled_height(200.0);
    area.show(ui, |ui| {
        for (at, title) in &shown {
            let mut is_shown = !field.items[*at].is_hidden;
            if ui.checkbox(&mut is_shown, title).changed() {
                let mut hidden = hidden();
                match is_shown {
                    true => hidden.retain(|own| own != at),
                    false => hidden.push(*at),
                }
                hide(hidden);
            }
        }
    });
    if has_more {
        let text = language.pick(
            "Показаны первые 200 значений, уточните поиск.",
            "The first 200 items are shown, refine the search.",
        );
        ui.label(RichText::new(text).weak());
    }
}
