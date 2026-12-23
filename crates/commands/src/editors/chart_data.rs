//! Диаграмма слайда и документа по полям операции: таблица данных и вид.

use ro_chart_book::Embedded;
use ro_i18n::{Language, Phrase};
use ro_slides::charts::{Chart, ChartSource, DataCell};
use ro_slides::shapes::Theme;
use serde_json::{Value, json};

use super::{message, on_off};
use crate::CommandError;
use crate::chart::{ChartData, ChartFields, grouping_name, kind_name, legend_name};

/// Кегль надписей новой диаграммы в сотых долях пункта.
pub(super) struct Look<'a> {
    pub theme: &'a Theme,
    pub size: u32,
}

fn rows(
    fields: &ChartFields,
    language: Language,
) -> Result<Option<Vec<Vec<DataCell>>>, CommandError> {
    let values = match &fields.data {
        None => return Ok(None),
        Some(ChartData::Cells(values)) => values,
        Some(ChartData::Range(_)) => {
            return Err(CommandError::invalid(&Phrase::new(
                "здесь data — строки таблицы, диапазон задают только в книге",
                "here data is table rows, a range works only in a workbook",
            )));
        }
    };
    let cell = |value: &Value| match value {
        Value::Null => DataCell::Blank,
        Value::Number(number) => number.as_f64().map_or(DataCell::Blank, DataCell::Number),
        Value::String(text) => DataCell::Text(text.clone()),
        Value::Bool(value) => DataCell::Text(on_off(*value, language)),
        other => DataCell::Text(other.to_string()),
    };
    let rows = values.iter().map(|row| row.iter().map(cell).collect());
    Ok(Some(rows.collect()))
}

/// Поля, которых нет у диаграммы слайда.
pub(super) fn check_slide(fields: &ChartFields) -> Result<(), CommandError> {
    match fields.to.is_none() && fields.width.is_none() && fields.height.is_none() {
        true => Ok(()),
        false => Err(CommandError::invalid(&Phrase::new(
            "место и размер диаграммы на слайде задаёт rect",
            "use rect to place and size a chart on a slide",
        ))),
    }
}

pub(super) fn create(
    fields: &ChartFields,
    look: &Look<'_>,
    language: Language,
) -> Result<Embedded, CommandError> {
    let table = rows(fields, language)?.ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "укажите data: строки таблицы с заголовками",
            "set data: table rows with headings",
        ))
    })?;
    let change = fields.change()?;
    let made = ro_chart_book::create(&table, fields.by()?, &change, look.theme, look.size);
    made.map_err(|error| message(&error))
}

pub(super) fn change(
    known: (&Chart, &ChartSource),
    fields: &ChartFields,
    theme: &Theme,
    language: Language,
) -> Result<Embedded, CommandError> {
    let by = fields.by()?;
    let table = match rows(fields, language)? {
        // Одно направление рядов меняют у прежних данных.
        None if by.is_some() => Some(known.0.table()),
        table => table,
    };
    let table = table.as_deref().map(|table| (table, by));
    let made = ro_chart_book::edit(known, &fields.change()?, table, theme);
    made.map_err(|error| message(&error))
}

/// Вид диаграммы для ответа `read`. Числа рядов перечислены отдельно.
pub(super) fn describe(chart: &Chart) -> Value {
    let names: Vec<String> = chart.series.iter().map(|own| own.title()).collect();
    let mut output = json!({
        "kind": kind_name(chart),
        "legend": legend_name(chart),
        "names": names,
        "categories": chart.categories(),
    });
    if let Some(title) = &chart.title {
        output["title"] = title.as_str().into();
    }
    if let Some(grouping) = grouping_name(chart) {
        output["grouping"] = grouping.into();
    }
    output
}

/// Краткая запись для перечня изменений.
pub(super) fn summary(chart: &Chart) -> String {
    let mut parts = vec![kind_name(chart).to_owned()];
    parts.extend(chart.title.clone());
    for own in &chart.series {
        let values = own.values.points.iter();
        let values = values.map(|value| value.map_or("–".to_owned(), |value| value.to_string()));
        let values: Vec<String> = values.collect();
        parts.push(format!("{}: {}", own.title(), values.join("; ")));
    }
    parts.join(", ")
}
