//! Итоги для сводной таблицы: группы на каждом уровне осей и меры в них.

use std::collections::HashSet;
use std::rc::Rc;

use crate::dataset::{Dataset, Place};
use crate::eval::{Eval, on_deep_stack};
use crate::fault::Fault;
use crate::report::ReportField;
use crate::scalar::{Key, Kind, Scalar};

/// Поле модели, которое можно поставить в сводную.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelField {
    Column {
        table: String,
        column: String,
        is_date: bool,
        /// Все непустые значения — числа.
        is_number: bool,
    },
    Measure {
        name: String,
        /// Числовой формат Excel. Пусто — общий.
        format: String,
    },
}

/// Что посчитать. Поля осей перечислены от внешнего к внутреннему.
#[derive(Debug, Clone, Default)]
pub struct PivotQuery {
    pub rows: Vec<ReportField>,
    pub columns: Vec<ReportField>,
    /// Поле и значения, которые в нём видны.
    pub filters: Vec<(ReportField, Vec<Scalar>)>,
    /// Формулы DAX.
    pub values: Vec<String>,
}

/// Группы осей и значения в каждой паре групп.
#[derive(Debug, Clone, Default)]
pub struct PivotAnswer {
    /// Ключи групп всех уровней. Первый ключ пустой — вся ось.
    pub rows: Vec<Vec<Scalar>>,
    pub columns: Vec<Vec<Scalar>>,
    /// Строка, столбец, номер формулы.
    pub cells: Vec<Vec<Vec<Scalar>>>,
}

fn prefix(key: &[Scalar]) -> Vec<Key> {
    key.iter().map(Scalar::key).collect()
}

/// Все группы сочетаний: само сочетание и то, что над ним.
fn levels(leaves: Vec<Vec<Scalar>>) -> Vec<Vec<Scalar>> {
    let mut known = HashSet::new();
    let mut output = vec![Vec::new()];
    for leaf in leaves {
        for depth in 1..=leaf.len() {
            if known.insert(prefix(&leaf[..depth])) {
                output.push(leaf[..depth].to_vec());
            }
        }
    }
    output
}

/// Какие группы показать. Сочетания без значений не показываются. Если значение
/// есть только у самой группы, остаются и её сочетания.
fn shown(keys: &[Vec<Scalar>], depth: usize, is_filled: impl Fn(usize) -> bool) -> Vec<bool> {
    let filled: Vec<bool> = (0..keys.len()).map(is_filled).collect();
    let names: Vec<Vec<Key>> = keys.iter().map(|own| prefix(own)).collect();
    let mut kept = HashSet::new();
    let mut keep = |name: &[Key]| {
        for depth in 0..=name.len() {
            kept.insert(name[..depth].to_vec());
        }
    };
    let leaves = || (0..keys.len()).filter(|at| keys[*at].len() == depth);
    let mut alive = HashSet::new();
    for at in leaves().filter(|at| filled[*at]) {
        keep(&names[at]);
        for depth in 0..=depth {
            alive.insert(names[at][..depth].to_vec());
        }
    }
    let lonely: HashSet<&[Key]> = (0..keys.len())
        .filter(|at| filled[*at] && !names[*at].is_empty() && !alive.contains(&names[*at]))
        .map(|at| names[at].as_slice())
        .collect();
    if !lonely.is_empty() {
        for at in leaves() {
            if (1..depth).any(|level| lonely.contains(&names[at][..level])) {
                keep(&names[at]);
            }
        }
    }
    names
        .iter()
        .map(|name| name.is_empty() || kept.contains(name))
        .collect()
}

impl Dataset {
    /// Столбцы таблиц и меры модели в порядке описания.
    pub fn pivot_fields(&self) -> Vec<ModelField> {
        let columns = self.tables.iter().flat_map(|table| {
            table.columns.iter().map(|own| ModelField::Column {
                table: table.name.to_string(),
                column: own.name.to_string(),
                is_date: own.kind == Kind::Date,
                is_number: own.kind == Kind::Number,
            })
        });
        let measures = self.measures.iter().map(|own| ModelField::Measure {
            name: own.name.to_string(),
            format: own.format.clone(),
        });
        columns.chain(measures).collect()
    }

    /// Разные значения столбца по возрастанию.
    pub fn members_of(
        &self,
        field: &ReportField,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<Scalar>, Fault> {
        let place = self.place(&field.table, &field.column)?;
        on_deep_stack(|| {
            let stop = || stop();
            let mut eval = Eval::new(self, &stop);
            let lines = self.members(&mut eval, &[place])?;
            Ok(lines.into_iter().flatten().collect())
        })
    }

    /// Считает группы и значения сводной.
    pub fn pivot(
        &self,
        query: &PivotQuery,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<PivotAnswer, Fault> {
        on_deep_stack(|| self.pivoted(query, stop))
    }

    fn pivoted(
        &self,
        query: &PivotQuery,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<PivotAnswer, Fault> {
        let place = |own: &ReportField| self.place(&own.table, &own.column);
        let places = |list: &[ReportField]| -> Result<Vec<Place>, Fault> {
            list.iter().map(place).collect()
        };
        let (rows, columns) = (places(&query.rows)?, places(&query.columns)?);
        let mut filters = Vec::with_capacity(query.filters.len());
        for (field, values) in &query.filters {
            filters.push((place(field)?, values.clone()));
        }
        let stop = || stop();
        let mut eval = Eval::new(self, &stop);
        eval.restrict(&filters);
        let mut nodes = Vec::with_capacity(query.values.len());
        for formula in &query.values {
            let expr = crate::syntax::expression(formula).map_err(|fault| fault.at(formula))?;
            nodes.push(eval.bind(&expr).map_err(|fault| fault.at(formula))?);
        }
        let row_keys = levels(self.members(&mut eval, &rows)?);
        let column_keys = levels(self.members(&mut eval, &columns)?);
        if nodes.is_empty() {
            return Ok(PivotAnswer {
                cells: vec![vec![Vec::new(); column_keys.len()]; row_keys.len()],
                rows: row_keys,
                columns: column_keys,
            });
        }
        eval.spend(
            row_keys
                .len()
                .saturating_mul(column_keys.len())
                .saturating_mul(nodes.len()),
        )?;
        let mut cells = Vec::with_capacity(row_keys.len());
        for row in &row_keys {
            let mut line = Vec::with_capacity(column_keys.len());
            for column in &column_keys {
                let mut all = eval.context.filters.clone();
                for (places, key) in [(&rows, row), (&columns, column)] {
                    for (place, value) in places.iter().zip(key) {
                        all.push(eval.value_filter(*place, [value]));
                    }
                }
                let context = Rc::new(eval.context.with(all));
                let mut scope = rows[..row.len()].to_vec();
                scope.extend(&columns[..column.len()]);
                eval.scope = scope;
                let mut own = Vec::with_capacity(nodes.len());
                for node in &nodes {
                    own.push(eval.within(context.clone(), |eval| eval.value(node))?);
                }
                line.push(own);
            }
            cells.push(line);
        }
        let has = |own: &[Scalar]| own.iter().any(|value| !value.is_blank());
        let down = shown(&row_keys, rows.len(), |at| {
            cells[at].iter().any(|own| has(own))
        });
        let across = shown(&column_keys, columns.len(), |at| {
            cells.iter().any(|line| has(&line[at]))
        });
        Ok(PivotAnswer {
            rows: kept(row_keys, &down),
            columns: kept(column_keys, &across),
            cells: kept(cells, &down)
                .into_iter()
                .map(|line| kept(line, &across))
                .collect(),
        })
    }
}

fn kept<T>(list: Vec<T>, wanted: &[bool]) -> Vec<T> {
    list.into_iter()
        .zip(wanted)
        .filter_map(|(own, is_kept)| is_kept.then_some(own))
        .collect()
}
