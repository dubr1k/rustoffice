//! Группировка с итогами: GROUPBY и PIVOTBY.

use std::cmp::Ordering;

use super::Row;
use crate::coerce;
use crate::eval::{Call, Lambda};
use crate::value::{Array, ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("GROUPBY", "aarr?r?r?r?r?", group_by),
    ("PIVOTBY", "aaarr?r?r?r?r?r?r?", pivot_by),
];

/// Строка или столбец результата: группа либо итог.
struct Line {
    labels: Vec<Value>,
    /// Номера исходных записей.
    records: Vec<usize>,
    /// Записи группы уровнем выше.
    parent: Vec<usize>,
}

/// Настройки одной оси.
struct Axis<'a> {
    fields: &'a Array,
    sort: Vec<i64>,
    /// Сколько уровней итогов показывать. Отрицательное число ставит их сверху.
    depth: i64,
    flat: bool,
}

struct Aggregation {
    functions: Vec<(Value, Value)>,
    /// Функции идут по строкам, а не по столбцам.
    vertical: bool,
}

/// Данные, общие для расчёта каждой ячейки результата.
struct Source {
    values: std::sync::Arc<Array>,
    aggregation: Aggregation,
}

impl Source {
    fn subset(&self, records: &[usize], column: usize) -> Value {
        let cells: Vec<Value> = records
            .iter()
            .map(|record| self.values.get(*record, column).clone())
            .collect();
        Value::array(Array::column(cells))
    }

    fn compute(
        &self,
        call: &mut Call<'_, '_>,
        function: usize,
        column: usize,
        records: &[usize],
        total: &[usize],
    ) -> Value {
        if records.is_empty() {
            return Value::text("");
        }
        let callee = &self.aggregation.functions[function].0;
        let pairs = match callee {
            Value::Lambda(lambda) => match lambda.as_ref() {
                Lambda::Builtin(name) => *name == "PERCENTOF",
                Lambda::Custom { parameters, .. } => parameters.len() > 1,
            },
            _ => false,
        };
        let mut arguments = vec![self.subset(records, column)];
        if pairs {
            arguments.push(self.subset(total, column));
        }
        let value = call.evaluator.invoke(callee, arguments);
        call.evaluator.first_cell(value)
    }
}

fn read_functions(call: &mut Call<'_, '_>, index: usize) -> Result<Aggregation, ErrorKind> {
    let language = call.language();
    let named = |value: &Value| match value {
        Value::Lambda(lambda) => match lambda.as_ref() {
            Lambda::Builtin(name) => {
                let entry = crate::catalog::find(name);
                let shown = entry.map_or(*name, |entry| language.pick(entry.russian, entry.name));
                Ok((value.clone(), Value::text(shown)))
            }
            Lambda::Custom { .. } => Ok((
                value.clone(),
                Value::text(language.pick("ПОЛЬЗОВАТЕЛЬСКАЯ", "CUSTOM")),
            )),
        },
        Value::Error(kind) => Err(*kind),
        _ => Err(ErrorKind::Value),
    };
    let raw = call.raw(index).clone();
    let Value::Array(array) = &raw else {
        return Ok(Aggregation {
            functions: vec![named(&raw)?],
            vertical: false,
        });
    };
    // Вторая строка или столбец массива может задавать подписи.
    let labelled = |row: usize, column: usize| {
        row < array.rows()
            && column < array.columns()
            && matches!(array.get(row, column), Value::Text(_))
    };
    let vertical = array.rows() > 1 && !labelled(1, 0);
    let count = if vertical {
        array.rows()
    } else {
        array.columns()
    };
    let mut functions = Vec::with_capacity(count);
    for position in 0..count {
        let (cell, label) = if vertical {
            ((position, 0), (position, 1))
        } else {
            ((0, position), (1, position))
        };
        let (function, name) = named(array.get(cell.0, cell.1))?;
        let name = if labelled(label.0, label.1) {
            array.get(label.0, label.1).clone()
        } else {
            name
        };
        functions.push((function, name));
    }
    Ok(Aggregation {
        functions,
        vertical,
    })
}

/// Есть ли у данных заголовки и показывать ли их.
struct Headers {
    present: bool,
    shown: bool,
    generated: bool,
}

fn read_headers(
    call: &mut Call<'_, '_>,
    index: usize,
    values: &Array,
    levels: bool,
) -> Result<Headers, ErrorKind> {
    let (present, shown, generated) = if call.is_missing(index) {
        let found = values.rows() > 1
            && matches!(values.get(0, 0), Value::Text(_))
            && matches!(values.get(1, 0), Value::Number(_));
        (found, found && levels, false)
    } else {
        match call.integer(index)? {
            0 => (false, false, false),
            1 => (true, false, false),
            2 => (false, true, true),
            3 => (true, true, false),
            _ => return Err(ErrorKind::Value),
        }
    };
    Ok(Headers {
        present,
        shown,
        generated,
    })
}

fn read_sort(call: &mut Call<'_, '_>, index: usize, limit: usize) -> Result<Vec<i64>, ErrorKind> {
    if call.is_missing(index) {
        return Ok(Vec::new());
    }
    let language = call.language();
    let mut output = Vec::new();
    for cell in call.array(index)?.cells() {
        let order = coerce::to_number(cell, language)?.trunc();
        if order == 0.0 || order.abs() > limit as f64 {
            return Err(ErrorKind::Value);
        }
        output.push(order as i64);
    }
    Ok(output)
}

fn read_filter(
    call: &mut Call<'_, '_>,
    index: usize,
    first: usize,
    rows: usize,
) -> Result<Vec<usize>, ErrorKind> {
    if call.is_missing(index) {
        return Ok((first..rows).collect());
    }
    let language = call.language();
    let filter = call.array(index)?;
    let shift = match filter.len() {
        length if length == rows => 0,
        // Условие может не включать строку заголовков.
        length if length == rows - first => first,
        _ => return Err(ErrorKind::Value),
    };
    let mut output = Vec::new();
    for record in first..rows {
        if coerce::to_bool(&filter.cells()[record - shift], language)? {
            output.push(record);
        }
    }
    Ok(output)
}

impl Axis<'_> {
    fn levels(&self) -> usize {
        self.fields.columns()
    }

    /// Разбивает записи по значениям поля `level` и упорядочивает группы.
    fn split(
        &self,
        call: &mut Call<'_, '_>,
        source: &Source,
        records: &[usize],
        level: usize,
    ) -> Vec<Vec<usize>> {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        let mut places = std::collections::HashMap::new();
        for record in records {
            let key = super::arrays::identity(self.fields.get(*record, level));
            let place = *places.entry(key.clone()).or_insert_with(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[place].1.push(*record);
        }
        let mut groups: Vec<Vec<usize>> = groups.into_iter().map(|group| group.1).collect();
        let by_label = |a: &[usize], b: &[usize]| {
            coerce::compare(self.fields.get(a[0], level), self.fields.get(b[0], level))
        };
        groups.sort_by(|a, b| by_label(a, b));
        for order in self.sort.iter().rev() {
            let target = order.unsigned_abs() as usize - 1;
            let direct = |found: Ordering| if *order < 0 { found.reverse() } else { found };
            if target == level {
                groups.sort_by(|a, b| direct(by_label(a, b)));
            } else if target >= self.levels() {
                let position = target - self.levels();
                let count = source.values.columns();
                let mut keyed: Vec<(Value, Vec<usize>)> = groups
                    .into_iter()
                    .map(|group| {
                        let value = source.compute(
                            call,
                            position / count,
                            position % count,
                            &group,
                            records,
                        );
                        (value, group)
                    })
                    .collect();
                keyed.sort_by(|a, b| direct(coerce::compare(&a.0, &b.0)));
                groups = keyed.into_iter().map(|pair| pair.1).collect();
            }
        }
        groups
    }

    fn collect(
        &self,
        call: &mut Call<'_, '_>,
        source: &Source,
        records: &[usize],
        labels: &[Value],
        output: &mut Vec<Line>,
    ) {
        let level = labels.len();
        for group in self.split(call, source, records, level) {
            let mut labels = labels.to_vec();
            labels.push(self.fields.get(group[0], level).clone());
            if level + 1 == self.levels() {
                output.push(Line {
                    labels,
                    records: group,
                    parent: records.to_vec(),
                });
                continue;
            }
            // Глубина 2 добавляет итоги первого уровня, 3 — второго и так далее.
            let subtotal = !self.flat && self.depth.unsigned_abs() as usize >= level + 2;
            let total = subtotal.then(|| {
                let mut shown = labels.clone();
                shown.resize(self.levels(), Value::text(""));
                Line {
                    labels: shown,
                    records: group.clone(),
                    parent: records.to_vec(),
                }
            });
            let place = output.len();
            self.collect(call, source, &group, &labels, output);
            if let Some(total) = total {
                output.insert(if self.depth < 0 { place } else { output.len() }, total);
            }
        }
    }

    fn lines(&self, call: &mut Call<'_, '_>, source: &Source, records: &[usize]) -> Vec<Line> {
        let mut output = Vec::new();
        self.collect(call, source, records, &[], &mut output);
        if self.depth != 0 {
            let language = call.language();
            let name = if self.depth.unsigned_abs() > 1 {
                language.pick("Общий итог", "Grand Total")
            } else {
                language.pick("Итого", "Total")
            };
            let mut labels = vec![Value::text(name)];
            labels.resize(self.levels(), Value::text(""));
            let total = Line {
                labels,
                records: records.to_vec(),
                parent: records.to_vec(),
            };
            output.insert(if self.depth < 0 { 0 } else { output.len() }, total);
        }
        output
    }
}

fn read_depth(
    call: &mut Call<'_, '_>,
    index: usize,
    levels: usize,
    flat: bool,
) -> Result<i64, ErrorKind> {
    if call.is_missing(index) {
        return Ok(if levels > 1 && !flat { 2 } else { 1 });
    }
    let depth = call.integer(index)?;
    if depth.unsigned_abs() as usize > levels || (flat && depth.abs() > 1) {
        return Err(ErrorKind::Value);
    }
    Ok(depth)
}

fn header_names(
    array: &Array,
    headers: &Headers,
    ru: &str,
    en: &str,
    call: &Call<'_, '_>,
) -> Vec<Value> {
    (0..array.columns())
        .map(|column| {
            if headers.present && !headers.generated {
                array.get(0, column).clone()
            } else {
                Value::from(format!("{} {}", call.language().pick(ru, en), column + 1))
            }
        })
        .collect()
}

fn to_array(rows: Vec<Vec<Value>>) -> Output {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return Err(ErrorKind::Calc);
    }
    Ok(Value::array(Array::from_fn(
        rows.len(),
        width,
        |row, column| {
            rows[row]
                .get(column)
                .cloned()
                .unwrap_or_else(|| Value::text(""))
        },
    )))
}

fn group_by(call: &mut Call<'_, '_>) -> Output {
    let (fields, values) = (call.array(0)?, call.array(1)?);
    if fields.rows() != values.rows() {
        return Err(ErrorKind::Value);
    }
    let source = Source {
        aggregation: read_functions(call, 2)?,
        values,
    };
    let headers = read_headers(call, 3, &source.values, fields.columns() > 1)?;
    let flat = call.integer_or(7, 0)? == 1;
    let sorts = fields.columns() + source.values.columns() * source.aggregation.functions.len();
    let axis = Axis {
        depth: read_depth(call, 4, fields.columns(), flat)?,
        sort: read_sort(call, 5, sorts)?,
        flat,
        fields: &fields,
    };
    let records = read_filter(call, 6, usize::from(headers.present), fields.rows())?;
    if records.is_empty() {
        return Err(ErrorKind::Calc);
    }
    let lines = axis.lines(call, &source, &records);
    let functions = source.aggregation.functions.len();
    let vertical = source.aggregation.vertical;
    let names = header_names(&source.values, &headers, "Значение", "Value", call);
    let mut output: Vec<Vec<Value>> = Vec::new();
    if functions > 1 && !vertical {
        let mut row = vec![Value::text(""); fields.columns()];
        for (_, name) in &source.aggregation.functions {
            row.extend(std::iter::repeat_n(name.clone(), names.len()));
        }
        output.push(row);
    }
    if headers.shown {
        let mut row = header_names(&fields, &headers, "Поле строки", "Row Field", call);
        if vertical {
            row.push(Value::text(""));
        }
        for _ in 0..if vertical { 1 } else { functions } {
            row.extend(names.iter().cloned());
        }
        output.push(row);
    }
    for line in &lines {
        let mut cells = line.labels.clone();
        for function in 0..functions {
            if vertical {
                cells = line.labels.clone();
                cells.push(source.aggregation.functions[function].1.clone());
            }
            for column in 0..names.len() {
                cells.push(source.compute(call, function, column, &line.records, &records));
            }
            if vertical {
                output.push(cells.clone());
            }
        }
        if !vertical {
            output.push(cells);
        }
    }
    to_array(output)
}

fn pivot_by(call: &mut Call<'_, '_>) -> Output {
    let (row_fields, column_fields, values) = (call.array(0)?, call.array(1)?, call.array(2)?);
    if row_fields.rows() != values.rows() || column_fields.rows() != values.rows() {
        return Err(ErrorKind::Value);
    }
    let source = Source {
        aggregation: read_functions(call, 3)?,
        values,
    };
    let many = row_fields.columns() > 1 || column_fields.columns() > 1;
    let headers = read_headers(call, 4, &source.values, many)?;
    let count = source.values.columns() * source.aggregation.functions.len();
    let rows = Axis {
        depth: read_depth(call, 5, row_fields.columns(), false)?,
        sort: read_sort(call, 6, row_fields.columns() + count)?,
        flat: false,
        fields: &row_fields,
    };
    let columns = Axis {
        depth: read_depth(call, 7, column_fields.columns(), false)?,
        sort: read_sort(call, 8, column_fields.columns() + count)?,
        flat: false,
        fields: &column_fields,
    };
    let records = read_filter(call, 9, usize::from(headers.present), row_fields.rows())?;
    let relative = call.integer_or(10, 0)?;
    if !(0..=4).contains(&relative) {
        return Err(ErrorKind::Value);
    }
    if records.is_empty() {
        return Err(ErrorKind::Calc);
    }
    let row_lines = rows.lines(call, &source, &records);
    let column_lines = columns.lines(call, &source, &records);
    if row_lines.len() * column_lines.len() * count > crate::eval::MAX_ARRAY {
        return Err(ErrorKind::Num);
    }
    let vertical = source.aggregation.vertical;
    let functions = source.aggregation.functions.len();
    let across = if vertical { 1 } else { functions };
    let names = header_names(&source.values, &headers, "Значение", "Value", call);
    let side = row_fields.columns() + usize::from(vertical);
    let mut output: Vec<Vec<Value>> = Vec::new();
    for level in 0..column_fields.columns() {
        let mut row = vec![Value::text(""); side];
        for line in &column_lines {
            row.extend(std::iter::repeat_n(
                line.labels[level].clone(),
                across * names.len(),
            ));
        }
        output.push(row);
    }
    if across > 1 {
        let mut row = vec![Value::text(""); side];
        for _ in &column_lines {
            for (_, name) in &source.aggregation.functions {
                row.extend(std::iter::repeat_n(name.clone(), names.len()));
            }
        }
        output.push(row);
    }
    if headers.shown || names.len() > 1 {
        let mut row = if headers.shown {
            header_names(&row_fields, &headers, "Поле строки", "Row Field", call)
        } else {
            Vec::new()
        };
        row.resize(side, Value::text(""));
        for _ in 0..column_lines.len() * across {
            row.extend(names.iter().cloned());
        }
        output.push(row);
    }
    let cross = |a: &[usize], b: &[usize]| -> Vec<usize> {
        a.iter()
            .copied()
            .filter(|record| b.binary_search(record).is_ok())
            .collect()
    };
    let mut sorted_columns = Vec::with_capacity(column_lines.len());
    for line in &column_lines {
        let (mut own, mut parent) = (line.records.clone(), line.parent.clone());
        own.sort_unstable();
        parent.sort_unstable();
        sorted_columns.push((own, parent));
    }
    for line in &row_lines {
        let mut cells = line.labels.clone();
        for block in 0..if vertical { functions } else { 1 } {
            if vertical {
                cells = line.labels.clone();
                cells.push(source.aggregation.functions[block].1.clone());
            }
            for (own, parent) in &sorted_columns {
                let subset = cross(&line.records, own);
                let total = match relative {
                    0 => own.clone(),
                    1 => line.records.clone(),
                    2 => records.clone(),
                    3 => cross(&line.parent, own),
                    _ => cross(&line.records, parent),
                };
                for function in 0..across {
                    for column in 0..names.len() {
                        cells.push(source.compute(call, block + function, column, &subset, &total));
                    }
                }
            }
            if vertical {
                output.push(cells.clone());
            }
        }
        if !vertical {
            output.push(cells);
        }
    }
    to_array(output)
}
