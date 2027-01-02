//! Сводный отчёт по модели: поля в строках и столбцах, меры в значениях.

use serde::{Deserialize, Serialize};

use crate::dataset::{Dataset, Place, unknown_column, unknown_table};
use crate::eval::{Eval, combinations_in, on_deep_stack};
use crate::fault::Fault;
use crate::scalar::Scalar;

/// Столбец модели в строках, столбцах или отборе отчёта.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportField {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportFilter {
    pub table: String,
    pub column: String,
    /// Оставить строки с этими значениями, записанными текстом.
    pub values: Vec<String>,
}

/// Мера модели или формула DAX с подписью.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportValue {
    pub name: String,
    /// Пусто — мера модели с этим именем.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Report {
    #[serde(default)]
    pub rows: Vec<ReportField>,
    #[serde(default)]
    pub columns: Vec<ReportField>,
    pub values: Vec<ReportValue>,
    #[serde(default)]
    pub filters: Vec<ReportFilter>,
    /// Без строки и столбца общих итогов.
    #[serde(default)]
    pub without_totals: bool,
}

/// Готовая сетка: заголовки сверху и слева, затем значения.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grid {
    pub cells: Vec<Vec<Scalar>>,
    /// Сколько верхних строк и левых столбцов занимают подписи.
    pub header_rows: usize,
    pub header_columns: usize,
    /// Формат каждой меры по столбцам сетки.
    pub formats: Vec<String>,
}

impl Dataset {
    pub(crate) fn place(&self, table: &str, column: &str) -> Result<Place, Fault> {
        let at = self.find(table).ok_or_else(|| unknown_table(table))?;
        let place = self.tables[at].column(column);
        Ok((at, place.ok_or_else(|| unknown_column(table, column))?))
    }

    /// Строит отчёт. Сочетания без значений не выводятся.
    pub fn report(&self, report: &Report, stop: &(dyn Fn() -> bool + Sync)) -> Result<Grid, Fault> {
        if report.values.is_empty() {
            return Err(Fault::new(
                "добавьте в отчёт хотя бы одну меру",
                "add at least one measure to the report",
            ));
        }
        on_deep_stack(|| self.build(report, stop))
    }

    fn build(&self, report: &Report, stop: &(dyn Fn() -> bool + Sync)) -> Result<Grid, Fault> {
        let places = |fields: &[ReportField]| -> Result<Vec<Place>, Fault> {
            fields
                .iter()
                .map(|own| self.place(&own.table, &own.column))
                .collect()
        };
        let (rows, columns) = (places(&report.rows)?, places(&report.columns)?);
        let mut filters = Vec::new();
        for filter in &report.filters {
            let place = self.place(&filter.table, &filter.column)?;
            let known = &self.column(place).values;
            let values: Vec<Scalar> = known
                .iter()
                .filter(|own| {
                    let text = own.string();
                    filter
                        .values
                        .iter()
                        .any(|wanted| crate::definition::same(wanted, &text))
                })
                .cloned()
                .collect();
            filters.push((place, values));
        }
        let stop = || stop();
        let mut eval = Eval::new(self, &stop);
        eval.restrict(&filters);
        let mut nodes = Vec::new();
        for value in &report.values {
            let formula = if value.formula.is_empty() {
                format!("[{}]", value.name.replace(']', "]]"))
            } else {
                value.formula.clone()
            };
            let expr =
                crate::syntax::expression(&formula).map_err(|fault| fault.at(&value.name))?;
            nodes.push(eval.bind(&expr).map_err(|fault| fault.at(&value.name))?);
        }
        let row_keys = self.members(&mut eval, &rows)?;
        let column_keys = self.members(&mut eval, &columns)?;
        // Последний ключ без отбора — общий итог.
        let with_total = |mut keys: Vec<Vec<Scalar>>, fields: &[Place]| {
            if !fields.is_empty() && !report.without_totals {
                keys.push(Vec::new());
            }
            keys
        };
        let row_keys = with_total(row_keys, &rows);
        let column_keys = with_total(column_keys, &columns);
        eval.spend(row_keys.len().saturating_mul(column_keys.len()) * nodes.len())?;
        let mut body: Vec<Vec<Scalar>> = Vec::with_capacity(row_keys.len());
        for row in &row_keys {
            let mut line = Vec::with_capacity(column_keys.len() * nodes.len());
            for column in &column_keys {
                let mut all = eval.context.filters.clone();
                for (places, key) in [(&rows, row), (&columns, column)] {
                    for (place, value) in places.iter().zip(key) {
                        all.push(eval.value_filter(*place, [value]));
                    }
                }
                let context = std::rc::Rc::new(eval.context.with(all));
                let mut scope = rows[..row.len()].to_vec();
                scope.extend(&columns[..column.len()]);
                eval.scope = scope;
                for node in &nodes {
                    line.push(eval.within(context.clone(), |eval| eval.value(node))?);
                }
            }
            body.push(line);
        }
        Ok(laid_out(
            report,
            self,
            &rows,
            &columns,
            &row_keys,
            &column_keys,
            &body,
        ))
    }

    /// Существующие сочетания полей по порядку значений.
    pub(crate) fn members(
        &self,
        eval: &mut Eval<'_>,
        places: &[Place],
    ) -> Result<Vec<Vec<Scalar>>, Fault> {
        let mut output: Vec<Vec<Scalar>> = vec![Vec::new()];
        let mut at = 0;
        while at < places.len() {
            let table = places[at].0;
            let end = places[at..]
                .iter()
                .position(|own| own.0 != table)
                .map_or(places.len(), |next| at + next);
            let context = eval.context.clone();
            let part = combinations_in(eval, &context, &places[at..end], true);
            eval.spend(output.len().saturating_mul(part.len()))?;
            let lines = part.all_lines(self);
            output = output
                .into_iter()
                .flat_map(|own| {
                    lines
                        .iter()
                        .map(move |line| own.iter().chain(line.iter()).cloned().collect())
                })
                .collect();
            at = end;
        }
        output.sort_by(|a, b| {
            a.iter()
                .zip(b)
                .zip(places)
                .map(|((a, b), place)| self.column(*place).compare(a, b))
                .find(|own| own.is_ne())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(output)
    }
}

fn laid_out(
    report: &Report,
    data: &Dataset,
    rows: &[Place],
    columns: &[Place],
    row_keys: &[Vec<Scalar>],
    column_keys: &[Vec<Scalar>],
    body: &[Vec<Scalar>],
) -> Grid {
    let width = report.values.len();
    let total = || Scalar::text(data.language.pick("Общий итог", "Grand Total"));
    let blank = Scalar::text(data.language.pick("(пусто)", "(blank)"));
    let label = |value: &Scalar| {
        if value.is_blank() {
            blank.clone()
        } else {
            value.clone()
        }
    };
    // Пустые строки и столбцы целиком не показываем.
    let used_rows: Vec<usize> = (0..body.len())
        .filter(|at| body[*at].iter().any(|own| !own.is_blank()))
        .collect();
    let used_columns: Vec<usize> = (0..column_keys.len())
        .filter(|at| {
            body.iter().any(|line| {
                line[at * width..(at + 1) * width]
                    .iter()
                    .any(|own| !own.is_blank())
            })
        })
        .collect();
    let header_columns = rows.len().max(1);
    let header_rows = columns.len() + 1;
    let mut cells = Vec::with_capacity(used_rows.len() + header_rows);
    for (level, place) in columns.iter().enumerate() {
        let mut line = vec![Scalar::Blank; header_columns];
        line[header_columns - 1] = Scalar::Text(data.column(*place).name.clone());
        for at in &used_columns {
            let value = match column_keys[*at].get(level) {
                Some(value) => label(value),
                None if level == 0 => total(),
                None => Scalar::Blank,
            };
            line.push(value);
            line.extend(vec![Scalar::Blank; width - 1]);
        }
        cells.push(line);
    }
    let mut line: Vec<Scalar> = rows
        .iter()
        .map(|place| Scalar::Text(data.column(*place).name.clone()))
        .collect();
    line.resize(header_columns, Scalar::Blank);
    for _ in &used_columns {
        line.extend(report.values.iter().map(|own| Scalar::text(&own.name)));
    }
    cells.push(line);
    for at in used_rows {
        let mut line: Vec<Scalar> = row_keys[at].iter().map(label).collect();
        if row_keys[at].is_empty() && !rows.is_empty() {
            line.push(total());
        }
        line.resize(header_columns, Scalar::Blank);
        for column in &used_columns {
            line.extend_from_slice(&body[at][column * width..(column + 1) * width]);
        }
        cells.push(line);
    }
    let own_formats: Vec<String> = report
        .values
        .iter()
        .map(|own| {
            data.measure(&own.name)
                .filter(|_| own.formula.is_empty())
                .map_or_else(String::new, |at| data.measures[at].format.clone())
        })
        .collect();
    let mut formats = vec![String::new(); header_columns];
    for _ in &used_columns {
        formats.extend(own_formats.iter().cloned());
    }
    Grid {
        cells,
        header_rows,
        header_columns,
        formats,
    }
}
