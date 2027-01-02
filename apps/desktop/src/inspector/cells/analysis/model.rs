//! Раздел «Модель данных»: таблицы, связи, меры, столбцы, отчёт и DAX.

use egui::{Button, CollapsingHeader, ComboBox, TextEdit, Ui};
use ro_i18n::{Language, Phrase};
use ro_model::{Kpi, Measure, Relation, Report, ReportField, ReportValue, TableSource};
use ro_sheets::SheetsSession;
use ro_view_kit::Kit;

use super::{Panel, Work};
use crate::buttons::pill;
use crate::request::Request;

const TITLE: Phrase = Phrase::new("Модель данных", "Data model");

#[derive(Default)]
pub(super) struct Form {
    /// Последнее действие было в этом разделе.
    pub is_active: bool,
    from: String,
    to: String,
    measure: Named,
    column: Named,
    /// Столбец, по которому идёт порядок.
    sort_by: String,
    format: String,
    kpi: Target,
    report: Plan,
    dax: String,
}

/// Имя, таблица и формула меры или столбца.
#[derive(Default)]
struct Named {
    table: String,
    name: String,
    formula: String,
}

/// Цель меры и пороги в процентах от неё.
struct Target {
    measure: String,
    goal: String,
    low: u32,
    high: u32,
    is_lower_better: bool,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            measure: String::new(),
            goal: String::new(),
            low: 80,
            high: 100,
            is_lower_better: false,
        }
    }
}

#[derive(Default)]
struct Plan {
    name: String,
    rows: String,
    columns: String,
    /// Меры, снятые с отчёта. Новые меры попадают в него сами.
    skipped: Vec<String>,
}

/// `Таблица[Столбец]`.
fn place(text: &str) -> Option<(String, String)> {
    let (table, rest) = text.trim().split_once('[')?;
    let column = rest.strip_suffix(']')?;
    let table = table.trim().trim_matches('\'');
    (!table.is_empty() && !column.is_empty()).then(|| (table.to_owned(), column.to_owned()))
}

/// Поля через точку с запятой.
fn places(text: &str) -> Option<Vec<ReportField>> {
    text.split(';')
        .filter(|part| !part.trim().is_empty())
        .map(|part| place(part).map(|(table, column)| ReportField { table, column }))
        .collect()
}

pub(super) fn show(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    panel.header(ui, TITLE.get(language), "data model", true, |panel, ui| {
        tables(panel, ui, kit, session, output);
        if !session.model().data_model().tables.is_empty() {
            refresh(panel, ui, kit, session, output);
            part(
                ui,
                language,
                "relations",
                ("Связи", "Relationships"),
                |ui| {
                    relations(panel, ui, kit, session, output);
                },
            );
            part(ui, language, "measures", ("Меры", "Measures"), |ui| {
                measures(panel, ui, kit, session, output);
            });
            if !session.model().data_model().measures.is_empty() {
                let title = ("Показатели KPI", "KPIs");
                part(ui, language, "kpis", title, |ui| {
                    kpis(panel, ui, kit, session, output);
                });
            }
            let title = ("Вычисляемые столбцы", "Calculated columns");
            part(ui, language, "columns", title, |ui| {
                columns(panel, ui, kit, session, output);
            });
            pivot(panel, ui, kit, session, output);
            part(ui, language, "report", ("Отчёт", "Report"), |ui| {
                report(panel, ui, kit, session, output);
            });
            part(
                ui,
                language,
                "dax",
                ("Запрос DAX", "DAX query"),
                |ui| {
                    dax(panel, ui, kit, session, output);
                },
            );
        }
        panel.answer(ui, kit, session, true, output);
    });
}

fn part(
    ui: &mut Ui,
    language: Language,
    id: &str,
    (russian, english): (&str, &str),
    content: impl FnOnce(&mut Ui),
) {
    CollapsingHeader::new(language.pick(russian, english))
        .id_salt(id)
        .show(ui, content);
}

fn field(ui: &mut Ui, title: &str, value: &mut String, hint: &str) {
    let label = ui.label(title);
    ui.add(
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
}

fn formula(ui: &mut Ui, title: &str, value: &mut String, hint: &str) {
    let label = ui.label(title);
    ui.add(
        TextEdit::multiline(value)
            .code_editor()
            .hint_text(hint)
            .desired_rows(3)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
}

/// Строка определения с кнопкой удаления.
fn line(ui: &mut Ui, language: Language, at: usize, text: &str, hint: &str) -> bool {
    ui.push_id(at, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(text).on_hover_text(hint);
            ui.add(pill(language.pick("Убрать", "Remove"))).clicked()
        })
        .inner
    })
    .inner
}

fn tables(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let model = book.data_model();
    for (at, own) in model.tables.iter().enumerate() {
        let (kind, source) = match &own.source {
            TableSource::Sheet(source) => (language.pick("таблица листа", "sheet table"), source),
            TableSource::Query(source) => (language.pick("запрос", "query"), source),
            TableSource::Formula(source) => (language.pick("формула DAX", "DAX formula"), source),
            TableSource::Stored(source) => ("Power Pivot", source),
        };
        let text = format!("{} · {kind}", own.name);
        if line(ui, language, at, &text, source) {
            panel.model.is_active = true;
            let edit = book.remove_model_table(&own.name);
            panel.apply(session, edit, language, output);
        }
    }
    if book.has_unused_power_pivot() {
        ui.label(language.pick(
            "В книге есть модель Power Pivot.",
            "The workbook has a Power Pivot model.",
        ));
        let title = language.pick("Взять модель Power Pivot", "Use the Power Pivot model");
        let button = ui.button(title).on_hover_text(language.pick(
            "Таблицы, связи, меры и показатели появятся здесь. Модель в самом Excel не изменится.",
            "Its tables, relationships, measures and KPIs appear here. The model in Excel does not change.",
        ));
        if button.clicked() {
            panel.model.is_active = true;
            let edit = book.use_power_pivot();
            panel.apply(session, edit, language, output);
        }
    }
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.menu_button(language.pick("Добавить таблицу", "Add a table"), |ui| {
            let sheets = book.book.tables().iter().map(|own| own.name.clone());
            let sheets = sheets.map(TableSource::Sheet);
            let queries = book.sources.queries.iter().map(|own| own.name.clone());
            let mut is_empty = true;
            for source in sheets.chain(queries.map(TableSource::Query)) {
                let (TableSource::Sheet(name)
                | TableSource::Query(name)
                | TableSource::Formula(name)
                | TableSource::Stored(name)) = &source;
                if model.table(name).is_some() {
                    continue;
                }
                is_empty = false;
                let title = match &source {
                    TableSource::Query(_) => {
                        format!("{name} · {}", language.pick("запрос", "query"))
                    }
                    _ => name.clone(),
                };
                if ui.button(title).clicked() {
                    chosen = Some((name.clone(), source, None));
                    ui.close();
                }
            }
            if is_empty {
                ui.label(language.pick(
                    "Оформите данные таблицей или создайте запрос.",
                    "Format the data as a table or create a query.",
                ));
            }
        });
        let name = language.pick("Календарь", "Calendar");
        if !model.tables.is_empty()
            && model.table(name).is_none()
            && ui
                .add(pill(language.pick("Добавить календарь", "Add a calendar")))
                .on_hover_text(language.pick(
                    "Все дни от первого до последнего года модели. Свяжите с ним столбец дат.",
                    "Every day of the years in the model. Relate a date column to it.",
                ))
                .clicked()
        {
            let formula = language.pick(
                "ADDCOLUMNS(CALENDARAUTO(), \"Год\", YEAR([Date]), \"Квартал\", QUARTER([Date]), \"Месяц\", MONTH([Date]))",
                "ADDCOLUMNS(CALENDARAUTO(), \"Year\", YEAR([Date]), \"Quarter\", QUARTER([Date]), \"Month\", MONTH([Date]))",
            );
            chosen = Some((
                name.to_owned(),
                TableSource::Formula(formula.to_owned()),
                Some("Date".to_owned()),
            ));
        }
    });
    if let Some((name, source, date)) = chosen {
        panel.model.is_active = true;
        let edit = book.set_model_table(&name, source, date);
        panel.apply(session, edit, language, output);
    }
}

/// Отчёты и функции CUBE видят данные на момент последнего обновления.
fn refresh(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let title = language.pick("Обновить модель", "Refresh the model");
    let button = ui
        .add_enabled(panel.pending.is_none(), Button::new(title))
        .on_hover_text(language.pick(
            "Пересчитать отчёты и формулы с функциями CUBE по текущим данным.",
            "Recalculate the reports and the CUBE formulas from the current data.",
        ));
    if button.clicked() {
        panel.model.is_active = true;
        let task = panel.task(session, Work::RefreshModel);
        panel.start(task, output);
    }
}

/// Сводная с полями модели. Поля расставляются в разделе «Сводная таблица».
fn pivot(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let title = language.pick("Сводная по модели", "Model pivot table");
    let button = ui
        .add_enabled(panel.pending.is_none(), Button::new(title))
        .on_hover_text(language.pick(
            "Новый лист со сводной таблицей: поля всех таблиц модели и меры.",
            "A new sheet with a pivot table: fields of all model tables and measures.",
        ));
    if button.clicked() {
        panel.model.is_active = true;
        let task = panel.task(session, Work::AddPivot);
        panel.start(task, output);
    }
}

fn relations(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    for (at, own) in book.data_model().relations.iter().enumerate() {
        let text = format!(
            "{}[{}] → {}[{}]",
            own.from.0, own.from.1, own.to.0, own.to.1
        );
        let hint = if own.is_active {
            language.pick("Действует", "Active")
        } else {
            language.pick("Включается в USERELATIONSHIP", "Used by USERELATIONSHIP")
        };
        if line(ui, language, at, &text, hint) {
            panel.model.is_active = true;
            let edit = book.remove_relation(&own.from, &own.to);
            panel.apply(session, edit, language, output);
        }
    }
    let form = &mut panel.model;
    let title = language.pick("Столбец с повторами", "Column with repeats");
    let hint = language.pick("Продажи[Товар]", "Sales[Product]");
    field(ui, title, &mut form.from, hint);
    let title = language.pick("Столбец с уникальными ключами", "Column with unique keys");
    let hint = language.pick("Товары[Код]", "Products[Id]");
    field(ui, title, &mut form.to, hint);
    let ends = place(&form.from).zip(place(&form.to));
    let title = language.pick("Связать", "Relate");
    if ui.add_enabled(ends.is_some(), Button::new(title)).clicked()
        && let Some((from, to)) = ends
    {
        form.is_active = true;
        let edit = book.set_relation(Relation {
            from,
            to,
            is_active: true,
            both_ways: false,
        });
        if panel.apply(session, edit, language, output) {
            panel.model.from.clear();
            panel.model.to.clear();
        }
    }
}

/// Выбор таблицы модели. Первая таблица выбрана сразу.
fn table(ui: &mut Ui, language: Language, id: &str, session: &SheetsSession, value: &mut String) {
    let model = session.model().data_model();
    if model.table(value).is_none() {
        *value = model
            .tables
            .first()
            .map_or_else(String::new, |own| own.name.clone());
    }
    let label = ui.label(language.pick("Таблица", "Table"));
    ComboBox::from_id_salt(id)
        .selected_text(value.as_str())
        .show_ui(ui, |ui| {
            for own in &model.tables {
                ui.selectable_value(value, own.name.clone(), &own.name);
            }
        })
        .response
        .labelled_by(label.id);
}

fn measures(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let mut chosen = None;
    for (at, own) in book.data_model().measures.iter().enumerate() {
        ui.push_id(at, |ui| {
            ui.horizontal_wrapped(|ui| {
                let is_current = panel.model.measure.name == own.name;
                let label = ui.selectable_label(is_current, &own.name);
                if label.on_hover_text(&own.formula).clicked() {
                    chosen = Some(own.clone());
                }
                if ui.add(pill(language.pick("Убрать", "Remove"))).clicked() {
                    panel.model.is_active = true;
                    let edit = book.set_measure(&own.name, None);
                    panel.apply(session, edit, language, output);
                }
            });
        });
    }
    let form = &mut panel.model;
    if let Some(own) = chosen {
        form.measure = Named {
            table: own.table,
            name: own.name,
            formula: own.formula,
        };
        form.format = own.format;
    }
    table(
        ui,
        language,
        "measure table",
        session,
        &mut form.measure.table,
    );
    let title = language.pick("Имя меры", "Measure name");
    field(
        ui,
        title,
        &mut form.measure.name,
        language.pick("Итого", "Total"),
    );
    let title = language.pick("Формула DAX", "DAX formula");
    let hint = language.pick("SUM(Продажи[Сумма])", "SUM(Sales[Amount])");
    formula(ui, title, &mut form.measure.formula, hint);
    let title = language.pick("Числовой формат", "Number format");
    field(ui, title, &mut form.format, "#,##0.00");
    let is_ready = !form.measure.name.trim().is_empty() && !form.measure.formula.trim().is_empty();
    let (mut save, mut check) = (false, false);
    ui.horizontal_wrapped(|ui| {
        let title = language.pick("Сохранить меру", "Save the measure");
        save = ui.add_enabled(is_ready, Button::new(title)).clicked();
        let title = language.pick("Посчитать", "Calculate");
        let is_free = is_ready && panel.pending.is_none();
        check = ui.add_enabled(is_free, Button::new(title)).clicked();
    });
    if save {
        panel.model.is_active = true;
        let form = &panel.model;
        let name = form.measure.name.trim().to_owned();
        let measure = Measure {
            name: name.clone(),
            table: form.measure.table.clone(),
            formula: form.measure.formula.trim().to_owned(),
            format: form.format.trim().to_owned(),
        };
        let edit = book.set_measure(&name, Some(measure));
        panel.apply(session, edit, language, output);
    } else if check {
        let form = &panel.model.measure;
        let name = form.name.trim().replace('"', "\"\"");
        let body = form.formula.trim().trim_start_matches('=');
        let text = format!("ROW(\"{name}\", {body})");
        let task = panel.task(session, Work::RunDax(text));
        panel.start(task, output);
    }
}

fn kpis(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let model = book.data_model();
    for (at, own) in model.kpis.iter().enumerate() {
        let text = match &own.status {
            Some(_) => own.measure.clone(),
            None => format!("{} · {}–{} %", own.measure, own.low, own.high),
        };
        if line(ui, language, at, &text, &own.goal) {
            panel.model.is_active = true;
            let edit = book.set_kpi(&own.measure, None);
            panel.apply(session, edit, language, output);
        }
    }
    let form = &mut panel.model.kpi;
    if model.measure(&form.measure).is_none() {
        form.measure = model
            .measures
            .first()
            .map_or_else(String::new, |own| own.name.clone());
    }
    let label = ui.label(language.pick("Мера", "Measure"));
    ComboBox::from_id_salt("kpi measure")
        .selected_text(form.measure.as_str())
        .show_ui(ui, |ui| {
            for own in &model.measures {
                ui.selectable_value(&mut form.measure, own.name.clone(), &own.name);
            }
        })
        .response
        .labelled_by(label.id);
    let title = language.pick(
        "Цель: число или формула DAX",
        "Goal: a number or a DAX formula",
    );
    field(ui, title, &mut form.goal, "100000");
    for (title, value) in [
        (
            language.pick("Первый порог, % цели", "First threshold, % of the goal"),
            &mut form.low,
        ),
        (
            language.pick("Второй порог, % цели", "Second threshold, % of the goal"),
            &mut form.high,
        ),
    ] {
        let label = ui.label(title);
        ui.add(egui::DragValue::new(value).range(0..=10_000))
            .labelled_by(label.id);
    }
    let title = language.pick("Меньше — лучше", "Lower is better");
    ui.checkbox(&mut form.is_lower_better, title);
    let is_ready = !form.goal.trim().is_empty() && form.low <= form.high;
    let title = language.pick("Сохранить показатель", "Save the KPI");
    if ui.add_enabled(is_ready, Button::new(title)).clicked() {
        let kpi = Kpi {
            measure: form.measure.clone(),
            goal: form.goal.trim().to_owned(),
            low: form.low,
            high: form.high,
            is_lower_better: form.is_lower_better,
            status: None,
        };
        let edit = book.set_kpi(&kpi.measure.clone(), Some(kpi));
        panel.model.is_active = true;
        if panel.apply(session, edit, language, output) {
            panel.model.kpi = Target::default();
        }
    }
}

fn columns(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let known = book.data_model().tables.iter();
    let known = known.flat_map(|table| table.columns.iter().map(move |own| (table, own)));
    for (at, (table, own)) in known.enumerate() {
        let text = format!("{}[{}]", table.name, own.name);
        if line(ui, language, at, &text, &own.formula) {
            panel.model.is_active = true;
            let edit = book.set_model_column(&table.name, &own.name, None);
            panel.apply(session, edit, language, output);
        }
    }
    let form = &mut panel.model.column;
    table(ui, language, "column table", session, &mut form.table);
    field(
        ui,
        language.pick("Имя столбца", "Column name"),
        &mut form.name,
        "",
    );
    let title = language.pick("Формула DAX", "DAX formula");
    let hint = language.pick(
        "Продажи[Цена] * Продажи[Число]",
        "Sales[Price] * Sales[Quantity]",
    );
    formula(ui, title, &mut form.formula, hint);
    let is_ready = !form.name.trim().is_empty() && !form.formula.trim().is_empty();
    let title = language.pick("Добавить столбец", "Add the column");
    if ui.add_enabled(is_ready, Button::new(title)).clicked() {
        let edit = book.set_model_column(&form.table, &form.name, Some(form.formula.trim()));
        panel.model.is_active = true;
        if panel.apply(session, edit, language, output) {
            panel.model.column = Named::default();
        }
    }
    order(panel, ui, kit, session, output);
}

/// Порядок значений столбца: месяцы по номеру, а не по алфавиту.
fn order(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let book = session.model();
    let tables = book.data_model().tables.iter();
    let sorted = tables.flat_map(|table| table.sorted.iter().map(move |own| (table, own)));
    ui.separator();
    for (at, (table, own)) in sorted.enumerate() {
        let by = language.pick("по", "by");
        let text = format!("{}[{}] {by} [{}]", table.name, own.column, own.by);
        let hint = language.pick("Порядок значений", "Value order");
        if ui
            .push_id("sorted", |ui| line(ui, language, at, &text, hint))
            .inner
        {
            panel.model.is_active = true;
            let edit = book.sort_model_column(&table.name, &own.column, None);
            panel.apply(session, edit, language, output);
        }
    }
    let form = &mut panel.model;
    let title = language.pick("Упорядочить по столбцу", "Sort by column");
    let hint = language.pick("Номер месяца", "Month number");
    field(ui, title, &mut form.sort_by, hint);
    let is_ready = !form.column.name.trim().is_empty() && !form.sort_by.trim().is_empty();
    let title = language.pick("Задать порядок", "Set the order");
    if ui.add_enabled(is_ready, Button::new(title)).clicked() {
        let (table, name) = (form.column.table.clone(), form.column.name.clone());
        let edit = book.sort_model_column(&table, &name, Some(&form.sort_by));
        panel.model.is_active = true;
        if panel.apply(session, edit, language, output) {
            panel.model.sort_by.clear();
            panel.model.column.name.clear();
        }
    }
}

fn report(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let model = session.model().data_model();
    let mut measures: Vec<String> = Vec::new();
    for own in &model.measures {
        measures.push(own.name.clone());
        if let Some(kpi) = model.kpi(&own.name) {
            measures.extend([kpi.goal_name(), kpi.status_name()]);
        }
    }
    if measures.is_empty() {
        ui.label(language.pick("Сначала создайте меру.", "Create a measure first."));
        return;
    }
    let plan = &mut panel.model.report;
    if plan.name.is_empty() {
        language.pick("Отчёт", "Report").clone_into(&mut plan.name);
    }
    let hint = language.pick(
        "Товары[Группа]; Товары[Название]",
        "Products[Group]; Products[Name]",
    );
    field(ui, language.pick("Строки", "Rows"), &mut plan.rows, hint);
    let hint = language.pick("Календарь[Год]", "Calendar[Year]");
    field(
        ui,
        language.pick("Столбцы", "Columns"),
        &mut plan.columns,
        hint,
    );
    for own in &measures {
        let mut is_used = !plan.skipped.contains(own);
        if ui.checkbox(&mut is_used, own).changed() {
            if is_used {
                plan.skipped.retain(|name| name != own);
            } else {
                plan.skipped.push(own.clone());
            }
        }
    }
    field(
        ui,
        language.pick("Имя листа", "Sheet name"),
        &mut plan.name,
        "",
    );
    let values: Vec<ReportValue> = measures
        .iter()
        .filter(|own| !plan.skipped.contains(own))
        .map(|own| ReportValue {
            name: own.clone(),
            formula: String::new(),
        })
        .collect();
    let fields = places(&plan.rows).zip(places(&plan.columns));
    if fields.is_none() {
        ui.label(language.pick(
            "Поля записывайте как Таблица[Столбец], через точку с запятой.",
            "Write fields as Table[Column], separated by semicolons.",
        ));
    }
    let is_ready = panel.pending.is_none() && !values.is_empty() && fields.is_some();
    let title = language.pick("Построить отчёт", "Build the report");
    if ui.add_enabled(is_ready, Button::new(title)).clicked()
        && let Some((rows, columns)) = fields
    {
        let work = Work::Report {
            name: plan.name.trim().to_owned(),
            plan: Box::new(Report {
                rows,
                columns,
                values,
                ..Report::default()
            }),
        };
        let task = panel.task(session, work);
        panel.start(task, output);
    }
}

fn dax(
    panel: &mut Panel,
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let text = &mut panel.model.dax;
    let title = language.pick("Табличное выражение", "Table expression");
    let hint = language.pick(
        "SUMMARIZECOLUMNS(Товары[Группа], \"Сумма\", [Итого])",
        "SUMMARIZECOLUMNS(Products[Group], \"Amount\", [Total])",
    );
    formula(ui, title, text, hint);
    let text = text.trim().to_owned();
    let is_free = panel.pending.is_none() && !text.is_empty();
    let mut work = None;
    ui.horizontal_wrapped(|ui| {
        let title = language.pick("Выполнить", "Run");
        if ui.add_enabled(is_free, Button::new(title)).clicked() {
            work = Some(Work::RunDax(text.clone()));
        }
        let title = language.pick("На новый лист", "To a new sheet");
        if ui.add_enabled(is_free, Button::new(title)).clicked() {
            work = Some(Work::LoadDax {
                name: "DAX".to_owned(),
                text: text.clone(),
            });
        }
    });
    if let Some(work) = work {
        let task = panel.task(session, work);
        panel.start(task, output);
    }
}
