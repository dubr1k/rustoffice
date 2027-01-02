//! Общий вид результата запроса и отчёта: заголовки, значения и форматы.

use ro_calc::{ErrorKind, Value};
use ro_i18n::Language;
use ro_mashup::{Base, EXCEL_EPOCH, Table as QueryTable, Value as QueryValue};
use ro_model::Scalar;

use super::explained;
use crate::{EditError, NumberFormat};

/// Длиннее текст ячейка Excel не хранит.
const MAX_TEXT: usize = 32_767;

/// Формат столбца или отдельной ячейки.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Look {
    #[default]
    General,
    Date,
    Moment,
    Time,
    Duration,
    Percent,
    Money,
    /// Формат меры модели.
    Custom(String),
}

impl Look {
    pub fn format(&self, language: Language) -> NumberFormat {
        NumberFormat::new(match self {
            Self::General => return NumberFormat::default(),
            Self::Date => language.pick("dd.mm.yyyy", "yyyy-mm-dd"),
            Self::Moment => language.pick("dd.mm.yyyy hh:mm:ss", "yyyy-mm-dd hh:mm:ss"),
            Self::Time => "hh:mm:ss",
            Self::Duration => "[h]:mm:ss",
            Self::Percent => "0.00%",
            Self::Money => "#,##0.00",
            Self::Custom(code) => code,
        })
    }
}

/// Таблица, готовая к показу и записи на лист.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueryGrid {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<(Value, Look)>>,
    /// Ячейки с ошибками. На листе они пусты, как в Excel.
    pub errors: usize,
    /// Первая ошибка и место: строка с единицы и столбец.
    pub first_error: Option<(usize, String, String)>,
}

impl QueryGrid {
    /// Ответ языка M. Ошибки и вложенные значения учитываются отдельно.
    pub(super) fn from_query(
        table: &QueryTable,
        language: Language,
        date_1904: bool,
    ) -> Result<Self, EditError> {
        let mut grid = Self {
            columns: table.names.list().iter().map(ToString::to_string).collect(),
            ..Self::default()
        };
        let shift = if date_1904 { 1_462.0 } else { 0.0 };
        for (index, row) in table.rows.iter().enumerate() {
            let mut line = Vec::with_capacity(row.len());
            for (at, cell) in row.iter().enumerate() {
                line.push(match cell {
                    Ok(value) => shown(value, table.kinds[at].base, shift)?,
                    Err(fault) if fault.is_postponed() => (Value::text("[Table]"), Look::General),
                    Err(fault) => {
                        grid.errors += 1;
                        grid.first_error.get_or_insert_with(|| {
                            (
                                index + 1,
                                table.names.list()[at].to_string(),
                                fault.message(language).to_owned(),
                            )
                        });
                        (Value::Blank, Look::General)
                    }
                });
            }
            grid.rows.push(line);
        }
        Ok(grid)
    }

    /// Ответ DAX. Имена столбцов модели пишутся без таблицы, если не совпадают.
    pub(super) fn from_answer(answer: ro_model::Answer, date_1904: bool) -> Self {
        let names: Vec<&str> = answer.columns.iter().map(|own| &*own.name).collect();
        let columns = answer
            .columns
            .iter()
            .map(|own| {
                let repeats = names.iter().filter(|name| **name == own.name).count();
                match &own.table {
                    Some(table) if repeats > 1 => format!("{table}[{}]", own.name),
                    _ => own.name.clone(),
                }
            })
            .collect();
        Self {
            columns,
            rows: answer
                .rows
                .iter()
                .map(|row| row.iter().map(|own| scalar(own, date_1904)).collect())
                .collect(),
            ..Self::default()
        }
    }
}

pub(super) fn scalar(value: &Scalar, date_1904: bool) -> (Value, Look) {
    let shift = if date_1904 { 1_462.0 } else { 0.0 };
    match value {
        Scalar::Blank => (Value::Blank, Look::General),
        Scalar::Number(number) if number.is_infinite() => {
            (Value::Error(ErrorKind::Div0), Look::General)
        }
        Scalar::Number(number) => (Value::number(*number), Look::General),
        Scalar::Text(text) => (limited(text), Look::General),
        Scalar::Logical(value) => (Value::Bool(*value), Look::General),
        Scalar::Date(serial) => {
            let look = if serial.fract() == 0.0 {
                Look::Date
            } else if *serial < 1.0 {
                Look::Time
            } else {
                Look::Moment
            };
            (Value::number(serial - shift), look)
        }
    }
}

fn limited(text: &str) -> Value {
    if text.len() <= MAX_TEXT || text.chars().count() <= MAX_TEXT {
        return Value::text(text);
    }
    Value::text(text.chars().take(MAX_TEXT).collect::<String>())
}

fn shown(value: &QueryValue, base: Base, shift: f64) -> Result<(Value, Look), EditError> {
    let day = ro_mashup::TICKS_PER_DAY;
    let serial = |ticks: i64| {
        let start = i64::from(EXCEL_EPOCH) * day;
        (ticks - start) as f64 / day as f64 - shift
    };
    let dated = |number: f64, look| {
        if number < 0.0 {
            return Err(explained(
                "дата раньше 1900 года не помещается в ячейку, превратите её в текст",
                "a date before 1900 does not fit into a cell, convert it to text",
            ));
        }
        Ok((Value::number(number), look))
    };
    Ok(match value {
        QueryValue::Null => (Value::Blank, Look::General),
        QueryValue::Logical(value) => (Value::Bool(*value), Look::General),
        QueryValue::Number(number) if !number.is_finite() => {
            (Value::Error(ErrorKind::Num), Look::General)
        }
        QueryValue::Number(number) => (
            Value::number(*number),
            match base {
                Base::Percentage => Look::Percent,
                Base::Currency => Look::Money,
                _ => Look::General,
            },
        ),
        QueryValue::Text(text) => (limited(text), Look::General),
        QueryValue::Date(days) => dated(f64::from(days - EXCEL_EPOCH) - shift, Look::Date)?,
        QueryValue::DateTime(ticks) | QueryValue::DateTimeZone(ticks, _) => {
            dated(serial(*ticks), Look::Moment)?
        }
        QueryValue::Time(ticks) => (Value::number(*ticks as f64 / day as f64), Look::Time),
        QueryValue::Duration(ticks) => (Value::number(*ticks as f64 / day as f64), Look::Duration),
        // Excel показывает вложенные значения их видом.
        QueryValue::List(_) => (Value::text("[List]"), Look::General),
        QueryValue::Record(_) => (Value::text("[Record]"), Look::General),
        QueryValue::Table(_) => (Value::text("[Table]"), Look::General),
        QueryValue::Binary(_) => (Value::text("[Binary]"), Look::General),
        QueryValue::Function(_) => (Value::text("[Function]"), Look::General),
        QueryValue::Type(_) => (Value::text("[Type]"), Look::General),
    })
}
