//! Сводные таблицы для CLI и MCP. Адрес — имя сводной или ячейка в ней.

use ro_calc::{CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{
    DatePart, GroupBy, NoAccess, NumberFormat, Operation, PeriodUnit, PivotBase, PivotEdit,
    PivotField, PivotForm, PivotNeighbour, PivotOrder, PivotPeriod, PivotPlace, PivotRule,
    PivotSource, PivotSpec, PivotTable, PivotTest, PivotTop, PivotValueSpec, SheetsTransaction,
    Workbook,
};
use serde_json::{Value, json};

use super::message;
use super::sheets::resolve;
use crate::pivot::{PivotBy, PivotCondition, PivotFunction, PivotLayout, PivotShare, PivotSort};
use crate::scratch::Scratch;
use crate::{
    Change, CommandError, Edit, ErrorCode, Item, PivotFields, PivotMeasure, PivotSettings,
};

pub(super) fn find<'a>(
    book: &'a Workbook,
    at: &str,
) -> Result<(SheetId, &'a PivotTable), CommandError> {
    let named = book.pivot_named(at.trim(), None);
    let found = named.or_else(|| {
        let (sheet, range) = resolve(book, at).ok()?;
        book.pivot_at(CellKey::new(sheet, range.start))
    });
    let found = found.and_then(|pivot| book.pivot(pivot.id));
    found.ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "здесь нет сводной таблицы, создайте её операцией create_pivot",
            "there is no pivot table here, make one with create_pivot",
        ))
    })
}

/// Так подключение к модели данных называется в Excel.
const MODEL: &str = "ThisWorkbookDataModel";

/// Источник: имя таблицы Excel, ячейка в ней, диапазон или одна ячейка
/// заполненной области.
fn source(book: &Workbook, at: &str) -> Result<PivotSource, CommandError> {
    if at.trim().eq_ignore_ascii_case(MODEL) {
        return Ok(PivotSource::Model);
    }
    if let Some(table) = book.table(at.trim()) {
        return Ok(PivotSource::Table(table.table.name));
    }
    if book.named_area(at).is_some() {
        return Ok(PivotSource::Table(at.trim().to_owned()));
    }
    let (sheet, range) = resolve(book, at)?;
    Ok(book.pivot_source_at(sheet, range))
}

/// Поле и значение для сравнения. Значение ищется по подписи, а в новой сводной,
/// где подписей ещё нет, берётся как записано.
fn base(book: &Workbook, pivot: Option<&PivotTable>, own: &PivotMeasure) -> Option<PivotBase> {
    let field = own.base_field.clone()?;
    let item = own.base_item.as_deref().unwrap_or("previous").trim();
    let item = match item {
        "previous" => PivotNeighbour::Previous,
        "next" => PivotNeighbour::Next,
        label => {
            let wanted = label.to_lowercase();
            let known = pivot.and_then(|pivot| Some(&pivot.fields[pivot.field(&field)?]));
            let found = known.and_then(|known| {
                let mut items = known.items.iter();
                items.find(|item| book.pivot_item(known, item).to_lowercase() == wanted)
            });
            let typed = || match label.parse::<f64>() {
                Ok(number) => ro_calc::Value::Number(number),
                Err(_) => ro_calc::Value::text(label),
            };
            PivotNeighbour::Item(found.map_or_else(typed, |item| item.value.clone()))
        }
    };
    let field = pivot
        .and_then(|pivot| Some(pivot.fields[pivot.field(&field)?].name.clone()))
        .unwrap_or(field);
    Some(PivotBase { field, item })
}

fn measure(book: &Workbook, pivot: Option<&PivotTable>, own: &PivotMeasure) -> PivotValueSpec {
    PivotValueSpec {
        field: own.field.clone(),
        total: own.total.map(PivotFunction::total),
        show: own.show.map(PivotShare::show).unwrap_or_default(),
        base: base(book, pivot, own),
        name: own.name.clone(),
        number: own.number_format.as_deref().map(NumberFormat::new),
    }
}

fn style(name: &str) -> Result<Option<String>, CommandError> {
    let name = name.trim();
    if name == "none" {
        return Ok(None);
    }
    let short = name.strip_prefix("PivotStyle").unwrap_or(name);
    let is_known = ["Light", "Medium", "Dark"].into_iter().any(|kind| {
        let number = short.strip_prefix(kind).and_then(|rest| rest.parse().ok());
        number.is_some_and(|number: u32| (1..=28).contains(&number))
    });
    match is_known {
        true => Ok(Some(format!("PivotStyle{short}"))),
        false => Err(CommandError::invalid(&Phrase::new(
            "стиль сводной: Light1–Light28, Medium1–Medium28, Dark1–Dark28 или none",
            "pivot style: Light1 to Light28, Medium1 to Medium28, Dark1 to Dark28 or none",
        ))),
    }
}

fn area(book: &Workbook, sheet: SheetId, range: Range) -> String {
    let start = book.address(CellKey::new(sheet, range.start));
    format!("{start}:{}", range.end)
}

fn source_name(book: &Workbook, pivot: &PivotTable) -> Option<String> {
    match &pivot.source {
        PivotSource::Cells { sheet, range } => Some(area(book, *sheet, *range)),
        PivotSource::Table(name) => Some(name.clone()),
        PivotSource::Model => Some(MODEL.to_owned()),
        PivotSource::Outside => None,
    }
}

/// Читает данные модели. Запросам, которым нужны файлы, их передаёт отдельная
/// операция refresh_model перед этой.
fn read_model(scratch: &mut Scratch<Workbook>) -> Result<(), CommandError> {
    let done = scratch.model().refresh_model(&NoAccess, &|| false);
    let (edit, _) = done.map_err(|error| message(&error))?;
    scratch.commit(edit)
}

/// Названа ли сводная, которую Excel построил по модели Power Pivot.
fn is_cube(book: &Workbook, at: &str) -> bool {
    find(book, at).is_ok_and(|(_, own)| own.cube.is_some())
}

/// Строит по модели RustOffice такую же сводную на новом листе.
fn copy(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    if scratch.model().has_unused_power_pivot() {
        let taken = scratch.model().use_power_pivot();
        scratch.commit(taken.map_err(|error| message(&error))?)?;
    }
    if !scratch.model().has_model_data() {
        read_model(scratch)?;
    }
    let (_, own) = find(scratch.model(), at)?;
    let made = scratch.model().copy_cube_pivot(own.id, &|| false);
    scratch.commit(made.map_err(|error| message(&error))?)?;
    let book = scratch.model();
    let made = book.pivots().max_by_key(|(_, own)| own.id);
    let change = made.map(|(sheet, own)| Change {
        at: own.name.clone(),
        after: summary(book, sheet, own, language),
        ..Change::default()
    });
    Ok(change.into_iter().collect())
}

fn names(pivot: &PivotTable, axis: &[usize]) -> Vec<String> {
    let fields = axis.iter().filter_map(|field| pivot.fields.get(*field));
    fields.map(|field| field.name.clone()).collect()
}

fn base_item(book: &Workbook, pivot: &PivotTable, base: &PivotBase) -> String {
    match &base.item {
        PivotNeighbour::Previous => "previous".to_owned(),
        PivotNeighbour::Next => "next".to_owned(),
        PivotNeighbour::Item(value) => {
            let field = pivot.field(&base.field).map(|at| &pivot.fields[at]);
            let item = field.and_then(|own| own.items.iter().find(|item| item.value == *value));
            let text = field
                .zip(item)
                .map(|(field, item)| book.pivot_item(field, item));
            text.unwrap_or_default()
        }
    }
}

fn values(book: &Workbook, pivot: &PivotTable) -> Vec<Value> {
    let measures = pivot.values.iter().map(|own| {
        let field = pivot.fields.get(own.field);
        let mut value = json!({
            "name": own.name,
            "field": field.map(|field| field.name.as_str()),
        });
        if field.is_none_or(|field| !field.is_measure) {
            value["total"] = PivotFunction::name(own.total).into();
        }
        if own.show != Default::default() {
            value["show"] = PivotShare::name(own.show).into();
        }
        if let Some(base) = own.base.as_ref().filter(|_| own.show.needs_base()) {
            value["base_field"] = base.field.as_str().into();
            if own.show.needs_item() {
                value["base_item"] = base_item(book, pivot, base).into();
            }
        }
        if let Some(number) = &own.number {
            value["number_format"] = number.code().into();
        }
        value
    });
    measures.collect()
}

/// Поля с отбором и скрытыми значениями.
fn hidden(book: &Workbook, pivot: &PivotTable) -> Option<Value> {
    /// Длиннее перечень агенту не нужен.
    const MAX: usize = 50;
    let fields = pivot.fields.iter().filter(|field| field.is_filtered());
    let lists = fields.map(|field| {
        let items = field.items.iter().filter(|item| item.is_hidden);
        let items: Vec<String> = items
            .take(MAX)
            .map(|item| book.pivot_item(field, item))
            .collect();
        (field.name.clone(), json!(items))
    });
    let lists: serde_json::Map<String, Value> = lists.collect();
    (!lists.is_empty()).then(|| lists.into())
}

/// Поля, у групп которых свои функции итогов.
fn subtotals(pivot: &PivotTable) -> Option<Value> {
    let own = pivot.fields.iter();
    let own = own.filter(|field| field.has_subtotal && !field.subtotals.is_empty());
    let lists = own.map(|field| {
        let totals = field.subtotals.iter();
        let totals: Vec<&str> = totals.map(|own| PivotFunction::name(*own)).collect();
        (field.name.clone(), json!(totals))
    });
    let lists: serde_json::Map<String, Value> = lists.collect();
    (!lists.is_empty()).then(|| lists.into())
}

/// Сводные книги для её оглавления.
pub(super) fn outline(book: &Workbook, language: Language) -> Vec<Item> {
    let list = |axis: Vec<String>| (!axis.is_empty()).then_some(axis);
    let item = |(sheet, pivot): (SheetId, &PivotTable)| {
        Item::new(pivot.name.clone(), "pivot", String::new())
            .with("range", area(book, sheet, pivot.range))
            .maybe("source", source_name(book, pivot))
            .maybe(
                "saved_copy",
                (pivot.source == PivotSource::Outside && pivot.lock.is_none()).then_some(true),
            )
            .with(
                "fields",
                names(pivot, &(0..pivot.fields.len()).collect::<Vec<_>>()),
            )
            .maybe("rows", list(names(pivot, &pivot.rows)))
            .maybe("columns", list(names(pivot, &pivot.columns)))
            .maybe("filters", list(names(pivot, &pivot.pages)))
            .with("values", values(book, pivot))
            .maybe("values_on_rows", pivot.values_on_rows.then_some(true))
            .maybe("hidden", hidden(book, pivot))
            .maybe("subtotals", subtotals(pivot))
            .maybe("ranges", groups(book, pivot))
            .maybe("filter", conditions(pivot))
            .maybe(
                "layout",
                (pivot.form != PivotForm::Compact).then(|| PivotLayout::name(pivot.form)),
            )
            .maybe("locked", pivot.lock.map(|reason| reason.get(language)))
    };
    book.pivots().map(item).collect()
}

fn summary(book: &Workbook, sheet: SheetId, pivot: &PivotTable, language: Language) -> String {
    let mut parts = vec![area(book, sheet, pivot.range)];
    let axes = [
        (language.pick("строки", "rows"), &pivot.rows),
        (language.pick("столбцы", "columns"), &pivot.columns),
        (language.pick("фильтр", "filters"), &pivot.pages),
    ];
    for (title, axis) in axes {
        if !axis.is_empty() {
            parts.push(format!("{title}: {}", names(pivot, axis).join(", ")));
        }
    }
    let values: Vec<&str> = pivot.values.iter().map(|own| own.name.as_str()).collect();
    if !values.is_empty() {
        let values = values.join(", ");
        parts.push(tr!(language, "значения: {values}", "values: {values}"));
    }
    parts.join("; ")
}

/// Остаются ли все правки внутри разрешённой области.
fn stays(book: &Workbook, edit: &SheetsTransaction, home: SheetId, scope: Range) -> bool {
    let holds = |range: Range| scope.contains(range.start) && scope.contains(range.end);
    edit.operations.iter().all(|operation| match operation {
        Operation::SetCell { key, .. } | Operation::SetStyle { key, .. } => {
            key.sheet == home && scope.contains(key.cell)
        }
        Operation::SetPivots { sheet, pivots } => {
            let changed = pivots
                .iter()
                .filter(|new| book.pivot(new.id).is_none_or(|(_, old)| old != *new));
            *sheet == home
                && changed
                    .flat_map(|own| std::iter::once(own.range).chain(own.page_range()))
                    .all(holds)
        }
        Operation::SetWidth { sheet, .. } => *sheet == home,
        Operation::AddFormat { .. } => true,
        _ => false,
    })
}

pub(super) fn covers(book: &Workbook, scope: &str, edit: &Edit) -> bool {
    let Ok((home, scope)) = resolve(book, scope) else {
        return false;
    };
    let made = match edit {
        Edit::CreatePivot(fields) if fields.to.is_some() => create(book, fields),
        Edit::RefreshPivots { at: Some(at) } => {
            find(book, at).and_then(|(_, own)| run(book, own, &[]))
        }
        Edit::RemovePivot { at } => find(book, at)
            .and_then(|(_, own)| book.remove_pivot(own.id).map_err(|error| message(&error))),
        // Правка по шагам может занять больше места, чем её итог.
        _ => return false,
    };
    made.is_ok_and(|made| stays(book, &made, home, scope))
}

fn create(book: &Workbook, fields: &PivotFields) -> Result<SheetsTransaction, CommandError> {
    let place = match &fields.to {
        Some(to) => {
            let (sheet, range) = resolve(book, to)?;
            PivotPlace::Cell(CellKey::new(sheet, range.start))
        }
        None => PivotPlace::NewSheet,
    };
    let spec = PivotSpec {
        name: fields.name.clone(),
        rows: fields.rows.clone(),
        columns: fields.columns.clone(),
        pages: fields.filters.clone(),
        values: fields
            .values
            .iter()
            .map(|own| measure(book, None, own))
            .collect(),
        values_on_rows: fields.values_on_rows,
        form: fields.layout.map(PivotLayout::form).unwrap_or_default(),
    };
    let made = book.add_pivot(source(book, &fields.at)?, place, &spec);
    made.map_err(|error| message(&error))
}

fn run(
    book: &Workbook,
    pivot: &PivotTable,
    edits: &[PivotEdit],
) -> Result<SheetsTransaction, CommandError> {
    let done = book.edit_pivot(pivot.id, edits);
    done.map_err(|error| message(&error))
}

pub(super) fn unknown_field(name: &str) -> CommandError {
    CommandError::with(ErrorCode::NotFound, |language| {
        tr!(
            language,
            "в источнике сводной нет столбца «{name}»",
            "the pivot source has no column \"{name}\""
        )
    })
}

fn axis(pivot: &PivotTable, list: &[String]) -> Result<Vec<usize>, CommandError> {
    let find = |name: &String| pivot.field(name).ok_or_else(|| unknown_field(name));
    list.iter().map(find).collect()
}

/// Состав сводной: поля на осях, значения и общий вид.
fn structure(
    book: &Workbook,
    pivot: &PivotTable,
    settings: &PivotSettings,
) -> Result<Vec<PivotEdit>, CommandError> {
    let mut edits = Vec::new();
    edits.extend(settings.name.clone().map(PivotEdit::Rename));
    let axes = [&settings.rows, &settings.columns, &settings.filters];
    if axes.iter().any(|axis| axis.is_some()) {
        let mut new = Vec::new();
        for (list, known) in axes
            .into_iter()
            .zip([&pivot.rows, &pivot.columns, &pivot.pages])
        {
            new.push(match list {
                Some(list) => axis(pivot, list)?,
                None => known.clone(),
            });
        }
        // Поле, которое поставили на новую ось, с прежней уходит.
        let set = axes.map(Option::is_some);
        for index in 0..new.len() {
            if set[index] {
                continue;
            }
            let moved: Vec<usize> = (0..new.len())
                .filter(|other| set[*other])
                .flat_map(|other| new[other].clone())
                .collect();
            new[index].retain(|field| !moved.contains(field));
        }
        let mut new = new.into_iter();
        let mut next = || new.next().unwrap_or_default();
        edits.push(PivotEdit::Axes {
            rows: next(),
            columns: next(),
            pages: next(),
        });
    }
    if let Some(values) = &settings.values {
        let mut draft = pivot.clone();
        draft.values.clear();
        for own in values {
            let value = book.pivot_value(&draft, &measure(book, Some(pivot), own));
            draft.values.push(value.map_err(|error| message(&error))?);
        }
        edits.push(PivotEdit::Values(draft.values));
    }
    edits.extend(settings.values_on_rows.map(PivotEdit::ValuesOnRows));
    edits.extend(settings.layout.map(|own| PivotEdit::Form(own.form())));
    edits.extend(settings.row_totals.map(PivotEdit::RowTotals));
    edits.extend(settings.column_totals.map(PivotEdit::ColumnTotals));
    edits.extend(settings.subtotals_below.map(PivotEdit::SubtotalsBelow));
    edits.extend(
        settings
            .empty_as
            .clone()
            .map(|own| PivotEdit::Blank(Some(own))),
    );
    edits.extend(settings.merge_labels.map(PivotEdit::MergeLabels));
    edits.extend(settings.repeat_labels.map(PivotEdit::RepeatLabels));
    if let Some(name) = &settings.style {
        edits.push(PivotEdit::Style(style(name)?));
    }
    Ok(edits)
}

fn items(book: &Workbook, field: &PivotField, list: &[String]) -> Result<Vec<usize>, CommandError> {
    let shown: Vec<String> = field
        .items
        .iter()
        .map(|item| book.pivot_item(field, item).to_lowercase())
        .collect();
    let find = |name: &String| {
        let place = shown
            .iter()
            .position(|own| *own == name.trim().to_lowercase());
        place.ok_or_else(|| {
            CommandError::with(ErrorCode::NotFound, |language| {
                tr!(
                    language,
                    "у поля сводной нет значения «{name}», имена берутся из её подписей",
                    "the pivot field has no item \"{name}\", use the names from its labels"
                )
            })
        })
    };
    list.iter().map(find).collect()
}

/// Вычисляемое поле. Оно появляется раньше расстановки, чтобы его можно было
/// сразу поставить в значения.
fn calculated(settings: &PivotSettings) -> Result<Vec<PivotEdit>, CommandError> {
    let Some(formula) = &settings.formula else {
        return Ok(Vec::new());
    };
    let name = settings.field.clone().ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "имя вычисляемого поля задаётся в field",
            "the name of the calculated field goes in field",
        ))
    })?;
    Ok(vec![PivotEdit::Formula {
        name,
        formula: Some(formula.clone()).filter(|own| !own.trim().is_empty()),
        language: Language::English,
    }])
}

const TESTS: [PivotTest; 14] = [
    PivotTest::Equal,
    PivotTest::NotEqual,
    PivotTest::Begins,
    PivotTest::NotBegins,
    PivotTest::Ends,
    PivotTest::NotEnds,
    PivotTest::Contains,
    PivotTest::NotContains,
    PivotTest::Greater,
    PivotTest::GreaterEqual,
    PivotTest::Less,
    PivotTest::LessEqual,
    PivotTest::Between,
    PivotTest::NotBetween,
];

/// Граница диапазонов: число или дата.
fn edge(book: &Workbook, own: Option<&Value>) -> Result<Option<f64>, CommandError> {
    let Some(own) = own else {
        return Ok(None);
    };
    let found = match own {
        Value::String(text) => book
            .date_of(text.trim())
            .or_else(|| text.trim().replace(',', ".").parse().ok()),
        own => own.as_f64(),
    };
    found.map(Some).ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "в start и end нужно число или дата 2026-05-01",
            "start and end take a number or a date like 2026-05-01",
        ))
    })
}

/// Группы полей: шаг диапазонов и части дат.
fn groups(book: &Workbook, pivot: &PivotTable) -> Option<Value> {
    let lists = pivot.fields.iter().filter_map(|field| {
        let GroupBy::Numbers(steps) = &field.group.as_ref()?.by else {
            return None;
        };
        let edge = |number: f64| match steps.is_date {
            true => json!(book.iso_date(number)),
            false => json!(number),
        };
        let mut own = json!({"step": steps.step});
        if steps.keeps_start {
            own["start"] = edge(steps.start);
        }
        if steps.keeps_end {
            own["end"] = edge(steps.end);
        }
        Some((field.name.clone(), own))
    });
    let lists: serde_json::Map<String, Value> = lists.collect();
    (!lists.is_empty()).then(|| lists.into())
}

/// Имя отрезка времени в командах.
fn period_name(period: PivotPeriod) -> String {
    match period {
        PivotPeriod::Near { unit, shift } => {
            let place = (shift.signum() + 1) as usize;
            let unit = match unit {
                PeriodUnit::Day => return ["yesterday", "today", "tomorrow"][place].to_owned(),
                PeriodUnit::Week => "week",
                PeriodUnit::Month => "month",
                PeriodUnit::Quarter => "quarter",
                PeriodUnit::Year => "year",
            };
            format!("{}_{unit}", ["last", "this", "next"][place])
        }
        PivotPeriod::YearToDate => "year_to_date".to_owned(),
        PivotPeriod::Quarter(quarter) => format!("quarter{quarter}"),
        PivotPeriod::Month(month) => format!("month{month}"),
    }
}

/// Условие отбора из запроса.
fn condition(
    book: &Workbook,
    pivot: &PivotTable,
    field: &PivotField,
    own: &PivotCondition,
) -> Result<Option<PivotRule>, CommandError> {
    let wrong = |russian, english| CommandError::invalid(&Phrase::new(russian, english));
    let text = |own: &Option<Value>| match own {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(own) => own.to_string(),
        None => String::new(),
    };
    let (first, second) = (text(&own.value), text(&own.other));
    let number = |text: &str| -> Result<f64, CommandError> {
        let found = text.replace(',', ".").parse::<f64>().ok();
        found.ok_or_else(|| wrong("в value нужно число", "value has to be a number"))
    };
    let value = match &own.measure {
        None => 0,
        Some(name) => {
            let name = name.trim().to_lowercase();
            let mut values = pivot.values.iter();
            let found = values.position(|own| own.name.to_lowercase() == name);
            found.ok_or_else(|| {
                wrong(
                    "в measure нужно имя значения этой сводной",
                    "measure needs the name of a value of this pivot table",
                )
            })?
        }
    };
    if matches!(own.by, PivotBy::Top | PivotBy::Bottom) {
        let unit = own.unit.as_deref().unwrap_or("items");
        let unit = crate::pivot::UNITS.iter().position(|name| *name == unit);
        let unit = unit.and_then(|at| PivotTop::ALL.get(at)).copied();
        return Ok(Some(PivotRule::Top {
            value,
            count: number(&first)?,
            unit: unit.ok_or_else(|| {
                wrong(
                    "unit: items, percent или sum",
                    "unit: items, percent or sum",
                )
            })?,
            is_bottom: own.by == PivotBy::Bottom,
        }));
    }
    if own.by == PivotBy::Period {
        let found = PivotPeriod::all().find(|own| period_name(*own) == first);
        return found.map(|own| Some(PivotRule::Period(own))).ok_or_else(|| {
            wrong(
                "в value нужен отрезок времени: today, last_week, this_month, next_quarter, year_to_date, quarter1, month5",
                "value takes a period: today, last_week, this_month, next_quarter, year_to_date, quarter1, month5",
            )
        });
    }
    if own.by == PivotBy::None {
        return Ok(None);
    }
    let test = own.test.as_deref().unwrap_or("equal");
    let test = crate::pivot::TESTS.iter().position(|name| *name == test);
    let test = test.and_then(|at| TESTS.get(at)).copied();
    let test = test.ok_or_else(|| wrong("незнакомое сравнение в test", "unknown test"))?;
    let second = if test.has_second() {
        second
    } else {
        String::new()
    };
    let pair = |read: &dyn Fn(&str) -> Result<f64, CommandError>| {
        let other = if test.has_second() {
            read(&second)?
        } else {
            0.0
        };
        Ok::<_, CommandError>((read(&first)?, other))
    };
    Ok(Some(if own.by == PivotBy::Value {
        let (first, second) = pair(&number)?;
        PivotRule::Value {
            value,
            test,
            first,
            second,
        }
    } else if field.is_date && !test.is_textual() {
        let day = |text: &str| {
            let found = book.date_of(text).or_else(|| number(text).ok());
            found.ok_or_else(|| wrong("дата пишется как 2026-05-01", "write a date as 2026-05-01"))
        };
        let (first, second) = pair(&day)?;
        PivotRule::Date {
            test,
            first,
            second,
        }
    } else {
        PivotRule::Label {
            test,
            first,
            second,
        }
    }))
}

/// Условия отбора всех полей для оглавления книги.
fn conditions(pivot: &PivotTable) -> Option<Value> {
    let name = |test: &PivotTest| {
        let place = TESTS.iter().position(|own| own == test).unwrap_or_default();
        crate::pivot::TESTS[place]
    };
    let measure = |at: &usize| pivot.values.get(*at).map(|own| own.name.as_str());
    let mut lists = serde_json::Map::new();
    for field in &pivot.fields {
        let Some(rule) = &field.rule else {
            continue;
        };
        let mut own = match rule {
            PivotRule::Label {
                test,
                first,
                second,
            } => json!({"by": "label", "test": name(test), "value": first, "other": second}),
            PivotRule::Date {
                test,
                first,
                second,
            } => json!({"by": "label", "test": name(test), "value": first, "other": second}),
            PivotRule::Period(period) => json!({"by": "period", "value": period_name(*period)}),
            PivotRule::Value {
                value,
                test,
                first,
                second,
            } => json!({
                "by": "value", "test": name(test), "value": first, "other": second,
                "measure": measure(value),
            }),
            PivotRule::Top {
                value,
                count,
                unit,
                is_bottom,
            } => json!({
                "by": if *is_bottom { "bottom" } else { "top" }, "value": count,
                "unit": PivotTop::ALL.iter().position(|own| own == unit)
                    .map(|at| crate::pivot::UNITS[at]),
                "measure": measure(value),
            }),
        };
        let has_second = match rule {
            PivotRule::Label { test, .. }
            | PivotRule::Date { test, .. }
            | PivotRule::Value { test, .. } => test.has_second(),
            PivotRule::Top { .. } | PivotRule::Period(_) => false,
        };
        if !has_second && let Some(own) = own.as_object_mut() {
            own.remove("other");
        }
        lists.insert(field.name.clone(), own);
    }
    (!lists.is_empty()).then(|| lists.into())
}

/// Настройки одного поля.
fn details(
    book: &Workbook,
    pivot: &PivotTable,
    settings: &PivotSettings,
) -> Result<Vec<PivotEdit>, CommandError> {
    let has_details = settings.hidden.is_some()
        || settings.collapsed.is_some()
        || settings.sort.is_some()
        || settings.sort_by.is_some()
        || settings.subtotal.is_some()
        || settings.subtotals.is_some()
        || settings.filter.is_some()
        || settings.ranges.is_some()
        || settings.join.is_some()
        || settings.release.is_some()
        || settings.group.is_some();
    let Some(name) = &settings.field else {
        return match has_details {
            true => Err(CommandError::invalid(&Phrase::new(
                "укажите field: поле, к которому относятся настройки",
                "set field: the field these settings are for",
            ))),
            false => Ok(Vec::new()),
        };
    };
    if !has_details {
        return Ok(Vec::new());
    }
    let index = pivot.field(name).ok_or_else(|| unknown_field(name))?;
    let field = &pivot.fields[index];
    let mut edits = Vec::new();
    if let Some(list) = &settings.hidden {
        edits.push(PivotEdit::Hide {
            field: index,
            hidden: items(book, field, list)?,
        });
    }
    if let Some(list) = &settings.collapsed {
        let wanted = items(book, field, list)?;
        for (item, own) in field.items.iter().enumerate() {
            let is_collapsed = wanted.contains(&item);
            if own.is_collapsed != is_collapsed {
                edits.push(PivotEdit::Collapse {
                    field: index,
                    item,
                    is_collapsed,
                });
            }
        }
    }
    let order = match (&settings.sort_by, settings.sort) {
        (Some(name), sort) => {
            let title = name.trim().to_lowercase();
            let mut values = pivot.values.iter();
            let value = values.position(|own| own.name.to_lowercase() == title);
            let value = value.ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "в sort_by нужно имя значения этой сводной",
                    "sort_by needs the name of a value of this pivot table",
                ))
            })?;
            Some(PivotOrder::ByValue {
                value,
                descending: sort == Some(PivotSort::Descending),
            })
        }
        (None, Some(PivotSort::Ascending)) => Some(PivotOrder::Ascending),
        (None, Some(PivotSort::Descending)) => Some(PivotOrder::Descending),
        (None, Some(PivotSort::Manual)) => Some(PivotOrder::Manual),
        (None, None) => None,
    };
    edits.extend(order.map(|order| PivotEdit::Order {
        field: index,
        order,
    }));
    if let Some(own) = &settings.filter {
        edits.push(PivotEdit::Rule {
            field: index,
            rule: condition(book, pivot, field, own)?,
        });
    }
    edits.extend(settings.subtotals.as_ref().map(|list| {
        let totals = list.iter().map(|own| own.total()).collect();
        PivotEdit::Subtotals {
            field: index,
            totals,
        }
    }));
    edits.extend(settings.subtotal.map(|own| PivotEdit::Subtotal(index, own)));
    // Подписи сравниваются так, как их видно в сводной.
    let items = |list: &[String]| {
        let known = list.iter().map(|text| {
            let wanted = text.trim().to_lowercase();
            let mut all = field.items.iter();
            let found = all.find(|own| book.pivot_item(field, own).to_lowercase() == wanted);
            found.map(|own| own.value.clone()).ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "в поле нет такой подписи: поле должно стоять на строках, столбцах или в фильтре",
                    "the field has no such label: it has to be on rows, columns or in the filter",
                ))
            })
        });
        known.collect::<Result<Vec<_>, _>>()
    };
    if let Some(own) = &settings.join {
        edits.push(PivotEdit::Join {
            field: index,
            items: items(&own.items)?,
            name: own.name.clone(),
        });
    }
    if let Some(own) = &settings.release {
        edits.push(PivotEdit::Release {
            field: index,
            items: items(own)?,
        });
    }
    if let Some(own) = &settings.ranges {
        edits.push(PivotEdit::Ranges {
            field: index,
            steps: match own.step != 0.0 {
                true => Some((
                    edge(book, own.start.as_ref())?,
                    edge(book, own.end.as_ref())?,
                    own.step,
                )),
                false => None,
            },
        });
    }
    if let Some(list) = &settings.group {
        let parts = list.iter().map(|name| {
            DatePart::from_name(name.trim()).ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "в group перечисляются years, quarters, months, days, hours, minutes и seconds",
                    "group lists years, quarters, months, days, hours, minutes and seconds",
                ))
            })
        });
        // Группы меняют номера полей, поэтому идут последними.
        edits.push(PivotEdit::Group {
            field: index,
            parts: parts.collect::<Result<_, _>>()?,
        });
    }
    Ok(edits)
}

fn set(
    scratch: &mut Scratch<Workbook>,
    settings: &PivotSettings,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let (_, own) = find(scratch.model(), &settings.at)?;
    let id = own.id;
    if own.source == PivotSource::Model && !scratch.model().has_model_data() {
        read_model(scratch)?;
    }
    let (sheet, own) = scratch
        .model()
        .pivot(id)
        .ok_or_else(|| unknown_field(&settings.at))?;
    let before = summary(scratch.model(), sheet, own, language);
    let mut is_changed = false;
    // Каждый шаг опирается на поля и значения, которые дал предыдущий.
    for step in 0..4 {
        let book = scratch.model();
        let (_, own) = book.pivot(id).ok_or_else(|| unknown_field(&settings.at))?;
        let edits = match step {
            0 => match &settings.source {
                Some(at) => vec![PivotEdit::Source(source(book, at)?)],
                None => Vec::new(),
            },
            1 => calculated(settings)?,
            2 => structure(book, own, settings)?,
            _ => details(book, own, settings)?,
        };
        if !edits.is_empty() {
            let done = run(book, own, &edits)?;
            scratch.commit(done)?;
            is_changed = true;
        }
    }
    if !is_changed {
        return Err(CommandError::invalid(&Phrase::new(
            "укажите, что изменить в сводной",
            "say what to change in the pivot table",
        )));
    }
    let book = scratch.model();
    let after = book.pivot(id);
    Ok(after
        .map(|(sheet, own)| Change {
            at: own.name.clone(),
            before,
            after: summary(book, sheet, own, language),
            ..Change::default()
        })
        .into_iter()
        .collect())
}

fn refresh(
    scratch: &mut Scratch<Workbook>,
    at: Option<&str>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let state = |book: &Workbook| -> Vec<(String, String)> {
        let all = book.pivots();
        all.map(|(sheet, own)| (own.name.clone(), summary(book, sheet, own, language)))
            .collect()
    };
    let before = state(book);
    let is_model = |own: &PivotTable| own.source == PivotSource::Model;
    let wanted = match at {
        Some(at) => is_model(find(book, at)?.1),
        None => book.pivots().any(|(_, own)| is_model(own)),
    };
    if wanted {
        read_model(scratch)?;
    }
    let book = scratch.model();
    let done = match at {
        Some(at) => {
            let (_, own) = find(book, at)?;
            run(book, own, &[PivotEdit::Refresh])?
        }
        None => {
            let done = book.refresh_pivots();
            done.map_err(|error| message(&error))?.0
        }
    };
    let touched: Vec<String> = done
        .operations
        .iter()
        .filter_map(|operation| match operation {
            Operation::SetPivots { pivots, .. } => Some(pivots),
            _ => None,
        })
        .flatten()
        .filter(|own| own.records.is_some() || is_model(own))
        .map(|own| own.name.clone())
        .collect();
    scratch.commit(done)?;
    let pairs = before.into_iter().zip(state(scratch.model()));
    Ok(pairs
        .filter(|((name, _), _)| touched.contains(name))
        .map(|((at, before), (_, after))| Change {
            at,
            before,
            after,
            ..Change::default()
        })
        .collect())
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    match edit {
        Edit::CreatePivot(fields) if is_cube(scratch.model(), &fields.at) => {
            copy(scratch, &fields.at, language)
        }
        Edit::CreatePivot(fields) => {
            let is_model = source(scratch.model(), &fields.at)? == PivotSource::Model;
            if is_model && !scratch.model().has_model_data() {
                read_model(scratch)?;
            }
            let made = create(scratch.model(), fields)?;
            scratch.commit(made)?;
            let book = scratch.model();
            let made = book.pivots().max_by_key(|(_, own)| own.id);
            let change = made.map(|(sheet, own)| Change {
                at: own.name.clone(),
                after: summary(book, sheet, own, language),
                ..Change::default()
            });
            Ok(change.into_iter().collect())
        }
        Edit::SetPivot(settings) => set(scratch, settings, language),
        Edit::RefreshPivots { at } => refresh(scratch, at.as_deref(), language),
        Edit::RemovePivot { at } => {
            let (sheet, own) = find(scratch.model(), at)?;
            let (name, id) = (own.name.clone(), own.id);
            let before = summary(scratch.model(), sheet, own, language);
            let done = scratch.model().remove_pivot(id);
            scratch.commit(done.map_err(|error| message(&error))?)?;
            Ok(vec![Change {
                at: name,
                before,
                after: String::new(),
                ..Change::default()
            }])
        }
        _ => Ok(Vec::new()),
    }
}
