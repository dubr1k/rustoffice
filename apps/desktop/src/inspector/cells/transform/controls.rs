//! Поля задания. Условия и итоги хранятся до следующего расчёта этой книги.

use crate::buttons::pill;
use egui::{ComboBox, Ui};
use ro_i18n::Language;
use ro_sheets::{
    Aggregate, ConvertColumn, DataKind, SplitColumn, Transform, TransformFilter, TransformTest,
    TransformTotal,
};

#[derive(Default)]
pub(super) struct Form {
    pub name: String,
    columns: String,
    grouped: bool,
    groups: String,
    sorted: bool,
    order: u32,
    options: Transform,
}

fn field(ui: &mut Ui, title: &str, text: &mut String) {
    let label = ui.label(title);
    let field = ro_view_kit::singleline(text)
        .char_limit(512)
        .desired_width(f32::INFINITY);
    ui.add(field).labelled_by(label.id);
}

fn choose<T: Copy + PartialEq>(ui: &mut Ui, id: &str, selected: &mut T, choices: &[(T, &str)]) {
    let text = choices
        .iter()
        .find(|(value, _)| *value == *selected)
        .map_or("", |(_, label)| *label);
    ComboBox::from_id_salt(id)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for &(value, label) in choices {
                ui.selectable_value(selected, value, label);
            }
        });
}

fn index(ui: &mut Ui, label: &str, n: &mut u32, max: u32) {
    ui.horizontal_wrapped(|ui| {
        let text = ui.label(label);
        ui.add(egui::DragValue::new(n).range(1..=max))
            .labelled_by(text.id);
    });
}

fn filter(ui: &mut Ui, l: Language, rule: &mut TransformFilter, width: u32) {
    use DataKind::*;
    use TransformTest::*;
    index(ui, l.pick("Столбец", "Column"), &mut rule.column, width);
    ui.horizontal_wrapped(|ui| {
        choose(
            ui,
            "kind",
            &mut rule.kind,
            &[
                (Number, l.pick("Число", "Number")),
                (Text, l.pick("Текст", "Text")),
                (Date, l.pick("Дата", "Date")),
                (Boolean, l.pick("Логическое", "Boolean")),
                (Blank, l.pick("Пусто", "Blank")),
            ],
        );
        let tests = [
            (Equal, "="),
            (NotEqual, "≠"),
            (Greater, ">"),
            (AtLeast, "≥"),
            (Less, "<"),
            (AtMost, "≤"),
            (Contains, l.pick("Содержит", "Contains")),
        ];
        let count = match rule.kind {
            Blank | Boolean => 2,
            Text => 7,
            _ => 6,
        };
        if !tests[..count].iter().any(|(test, _)| *test == rule.test) {
            rule.test = Equal;
        }
        choose(ui, "operator", &mut rule.test, &tests[..count]);
    });
    match rule.kind {
        Blank => rule.value.clear(),
        Boolean => {
            let mut yes = rule.value == "true";
            ui.checkbox(&mut yes, l.pick("Истина", "True"));
            rule.value = yes.to_string();
        }
        Date => field(
            ui,
            l.pick("Дата (ГГГГ-ММ-ДД)", "Date (YYYY-MM-DD)"),
            &mut rule.value,
        ),
        _ => field(ui, l.pick("Значение", "Value"), &mut rule.value),
    }
}

fn total(ui: &mut Ui, l: Language, total: &mut TransformTotal, width: u32) {
    use Aggregate::*;
    index(ui, l.pick("Столбец", "Column"), &mut total.column, width);
    choose(
        ui,
        "total",
        &mut total.function,
        &[
            (Sum, l.pick("Сумма", "Sum")),
            (Average, l.pick("Среднее", "Average")),
            (Min, l.pick("Минимум", "Minimum")),
            (Max, l.pick("Максимум", "Maximum")),
        ],
    );
}

fn list(text: &str, width: u32) -> Option<Vec<u32>> {
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    text.split(',')
        .map(|s| {
            s.trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=width).contains(n))
        })
        .collect()
}

impl Form {
    pub(super) fn suggest(&mut self, language: Language) {
        self.name = language.pick("Без повторов", "Distinct").to_owned();
        self.options.distinct = true;
    }

    fn prepare(&mut self, ui: &mut Ui, l: Language, mut width: u32) -> u32 {
        let mut enabled = self.options.split.is_some();
        if ui
            .checkbox(&mut enabled, l.pick("Разделить столбец", "Split column"))
            .changed()
        {
            self.options.split = enabled.then(|| SplitColumn {
                column: 1,
                delimiter: ";".into(),
                parts: 2,
            });
        }
        if let Some(s) = &mut self.options.split {
            index(
                ui,
                l.pick("Исходный столбец", "Source column"),
                &mut s.column,
                width,
            );
            field(ui, l.pick("Разделитель", "Delimiter"), &mut s.delimiter);
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(l.pick("Число частей", "Number of parts"));
                ui.add(egui::DragValue::new(&mut s.parts).range(2..=64))
                    .labelled_by(label.id);
            });
            width += s.parts - 1;
            ui.label(l.pick(
                "Дальше считайте столбцы после разделения.",
                "Use column numbers after splitting below.",
            ));
        }
        let rules = &mut self.options.convert;
        let mut i = 0;
        rules.retain_mut(|rule| {
            i += 1;
            ui.push_id(("conversion", i), |ui| {
                index(ui, l.pick("Столбец", "Column"), &mut rule.column, width);
                choose(
                    ui,
                    "convert",
                    &mut rule.kind,
                    &[
                        (DataKind::Number, l.pick("Число", "Number")),
                        (DataKind::Date, l.pick("Дата ГГГГ-ММ-ДД", "Date YYYY-MM-DD")),
                        (DataKind::Boolean, "true / false"),
                        (DataKind::Text, l.pick("Текст", "Text")),
                    ],
                );
                !ui.add(pill(l.pick("Убрать преобразование", "Remove conversion")))
                    .clicked()
            })
            .inner
        });
        if rules.len() < 64
            && let Some(column) = (1..=width).find(|n| !rules.iter().any(|rule| rule.column == *n))
            && ui
                .button(l.pick("Преобразовать тип", "Convert type"))
                .clicked()
        {
            rules.push(ConvertColumn {
                column,
                kind: DataKind::Number,
            });
        }
        width
    }

    fn filters(&mut self, ui: &mut Ui, l: Language, width: u32) {
        let filters = &mut self.options.filters;
        let mut i = 0;
        filters.retain_mut(|f| {
            i += 1;
            ui.push_id(("filter", i), |ui| {
                filter(ui, l, f, width);
                !ui.add(pill(l.pick("Убрать условие", "Remove condition")))
                    .clicked()
            })
            .inner
        });
        if filters.len() < 16
            && ui
                .button(l.pick("Добавить условие", "Add condition"))
                .clicked()
        {
            filters.push(TransformFilter {
                column: 1,
                kind: DataKind::Number,
                test: TransformTest::Equal,
                value: String::new(),
            });
        }
    }

    fn totals(&mut self, ui: &mut Ui, l: Language, width: u32) {
        let totals = &mut self.options.totals;
        let mut i = 0;
        totals.retain_mut(|t| {
            i += 1;
            ui.push_id(("total", i), |ui| {
                total(ui, l, t, width);
                !ui.add(pill(l.pick("Убрать итог", "Remove total")))
                    .clicked()
            })
            .inner
        });
        if totals.len() < 63 && ui.button(l.pick("Добавить итог", "Add total")).clicked()
        {
            totals.push(TransformTotal {
                column: width,
                function: Aggregate::Sum,
            });
        }
    }

    pub fn show(&mut self, ui: &mut Ui, l: Language, width: u32) -> Option<Transform> {
        ui.label(l.pick(
            "Номера столбцов от 1 внутри выделения, через запятую.",
            "Enter column numbers from 1 within the selection, separated by commas.",
        ));
        let width = self.prepare(ui, l, width);
        self.filters(ui, l, width);
        ui.checkbox(
            &mut self.grouped,
            l.pick("Группировать и считать строки", "Group and count rows"),
        );
        let selected = if self.grouped {
            field(
                ui,
                l.pick("Столбцы группировки", "Group by columns"),
                &mut self.groups,
            );
            self.totals(ui, l, width);
            list(&self.groups, width)
        } else {
            field(
                ui,
                l.pick(
                    "Столбцы результата (пусто — все)",
                    "Output columns (empty for all)",
                ),
                &mut self.columns,
            );
            ui.checkbox(
                &mut self.options.distinct,
                l.pick("Убрать дубликаты", "Remove duplicates"),
            );
            list(&self.columns, width)
        };
        ui.checkbox(
            &mut self.sorted,
            l.pick("Сортировать результат", "Sort output"),
        );
        if self.sorted {
            index(
                ui,
                l.pick("Столбец результата", "Output column"),
                &mut self.order,
                64,
            );
            ui.checkbox(
                &mut self.options.descending,
                l.pick("По убыванию", "Descending"),
            );
        }
        field(
            ui,
            l.pick("Имя нового листа", "New sheet name"),
            &mut self.name,
        );
        let Some(columns) = selected else {
            ui.label(l.pick("Проверьте номера столбцов.", "Check the column numbers."));
            return None;
        };
        let mut plan = self.options.clone();
        if self.grouped {
            if columns.is_empty() && plan.totals.is_empty() {
                ui.label(l.pick("Задайте группу или итог.", "Choose a group or a total."));
                return None;
            }
            plan.group_by = columns;
            plan.distinct = false;
        } else {
            plan.columns = columns;
            plan.totals.clear();
        }
        plan.order_by = self.sorted.then_some(self.order.max(1));
        plan.descending &= self.sorted;
        (!self.name.trim().is_empty()).then_some(plan)
    }
}
