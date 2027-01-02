//! Сводная по модели данных: поля — столбцы таблиц и меры, итоги считает DAX.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_calc::Value;
use ro_calc::order::Rank;
use ro_i18n::Phrase;
use ro_model::{ModelField, PivotQuery, ReportField, Scalar};

use super::lines::{Cube, Pair};
use super::records::{Key, PivotRecords, sort_by_list};
use super::{PivotField, PivotOrder, PivotSource, PivotTable, PivotTotal};
use crate::analysis::{ModelCube, model_error, model_value};
use crate::{EditError, NumberFormat, Workbook};

pub(super) const NOT_READ: Phrase = Phrase::new(
    "данные модели ещё не прочитаны, нажмите «Обновить модель»",
    "the model data has not been read yet, choose Refresh the model",
);
const INNER_RULE: Phrase = Phrase::new(
    "отбор по итогу в сводной по модели работает только у внешнего поля строк или столбцов",
    "in a model pivot table the filter by total works only on the outer row or column field",
);
pub(super) const ONLY_VALUE: Phrase = Phrase::new(
    "меру модели можно поставить только в значения",
    "a model measure can only be placed in the values",
);

type Stop<'s> = &'s (dyn Fn() -> bool + Sync);

/// Данные, по которым строится сводная.
#[derive(Clone)]
pub(super) enum PivotData<'s> {
    Cells(Arc<PivotRecords>),
    Model(ModelData<'s>),
}

/// Снимок модели и признак отмены.
#[derive(Clone)]
pub(super) struct ModelData<'s> {
    cube: Arc<ModelCube>,
    fields: Arc<Vec<ModelField>>,
    stop: Stop<'s>,
}

/// Значения столбцов модели по номерам полей.
pub(super) type Members = HashMap<usize, Vec<Scalar>>;

fn name(field: &ModelField) -> String {
    match field {
        ModelField::Column { table, column, .. } => format!("{table}[{column}]"),
        ModelField::Measure { name, .. } => format!("[{name}]"),
    }
}

fn place(field: &ModelField) -> Option<ReportField> {
    match field {
        ModelField::Column { table, column, .. } => Some(ReportField {
            table: table.clone(),
            column: column.clone(),
        }),
        ModelField::Measure { .. } => None,
    }
}

/// Формула значения. Столбец складывается или считается неявной мерой.
fn formula(field: &ModelField, total: PivotTotal) -> String {
    let close = |name: &str| name.replace(']', "]]");
    match field {
        ModelField::Measure { name, .. } => format!("[{}]", close(name)),
        ModelField::Column { table, column, .. } => {
            let function = match total {
                PivotTotal::Sum => "SUM",
                PivotTotal::Count => "COUNTA",
                PivotTotal::Average => "AVERAGE",
                PivotTotal::Max => "MAX",
                PivotTotal::Min => "MIN",
                PivotTotal::Product => "PRODUCT",
                PivotTotal::Numbers => "COUNT",
                PivotTotal::Deviation => "STDEV.S",
                PivotTotal::DeviationAll => "STDEV.P",
                PivotTotal::Variance => "VAR.S",
                PivotTotal::VarianceAll => "VAR.P",
            };
            let table = table.replace('\'', "''");
            format!("{function}('{table}'[{}])", close(column))
        }
    }
}

impl PivotData<'_> {
    /// Поля новой сводной.
    pub fn fields(&self) -> Vec<PivotField> {
        match self {
            Self::Cells(records) => records
                .names
                .iter()
                .map(|name| PivotField::new(name))
                .collect(),
            Self::Model(model) => model.list(),
        }
    }
}

impl ModelData<'_> {
    fn list(&self) -> Vec<PivotField> {
        let mut output: Vec<PivotField> = self
            .fields
            .iter()
            .map(|field| PivotField::new(&name(field)))
            .collect();
        self.entitle(&mut output);
        output
    }

    fn value(&self, own: &Scalar) -> Value {
        model_value(own, self.cube.date_1904()).0
    }

    /// Поля модели и значения тех из них, что стоят на осях.
    pub fn records(&self, pivot: &PivotTable) -> Result<(PivotRecords, Members), EditError> {
        let axes = [&pivot.rows, &pivot.columns, &pivot.pages];
        let used: HashSet<String> = axes
            .into_iter()
            .flatten()
            .filter_map(|field| pivot.fields.get(*field))
            .map(|field| field.name.to_lowercase())
            .collect();
        let mut members = Members::new();
        let mut output = PivotRecords {
            names: Vec::new(),
            columns: Vec::new(),
            dates: Vec::new(),
        };
        for (index, field) in self.fields.iter().enumerate() {
            let name = name(field);
            let is_used = used.contains(&name.to_lowercase());
            let found = match place(field).filter(|_| is_used) {
                Some(place) => self
                    .cube
                    .data()
                    .members_of(&place, self.stop)
                    .map_err(|fault| model_error(&fault))?,
                None => Vec::new(),
            };
            let is_date = matches!(field, ModelField::Column { is_date: true, .. });
            output.names.push(name);
            output.dates.push(is_date);
            output
                .columns
                .push(found.iter().map(|own| self.value(own)).collect());
            if is_used {
                members.insert(index, found);
            }
        }
        Ok((output, members))
    }

    /// Подписи полей. Имя столбца без таблицы годится, если оно одно в модели.
    fn entitle(&self, fields: &mut [PivotField]) {
        let short = |field: &ModelField| match field {
            ModelField::Column { column, .. } => column.clone(),
            ModelField::Measure { name, .. } => name.clone(),
        };
        let mut count: HashMap<String, usize> = HashMap::new();
        for field in self.fields.iter() {
            *count.entry(short(field).to_lowercase()).or_default() += 1;
        }
        for (own, field) in fields.iter_mut().zip(self.fields.iter()) {
            own.is_measure = matches!(field, ModelField::Measure { .. });
            let short = short(field);
            if own.caption.is_none() && count[&short.to_lowercase()] == 1 {
                own.caption = Some(short);
            }
        }
    }

    /// Дополняет описание сводной тем, что известно из модели: подписями полей и
    /// форматами мер.
    pub fn describe(&self, pivot: &mut PivotTable) {
        self.entitle(&mut pivot.fields);
        for value in &mut pivot.values {
            if let ModelField::Measure { format, .. } = &self.fields[value.field]
                && value.number.is_none()
                && !value.show.is_percentage()
                && !format.is_empty()
            {
                value.number = Some(NumberFormat::new(format));
            }
        }
    }

    /// Ставит значения полей в порядок модели: месяцы — по номеру, если так
    /// задано у столбца.
    pub fn sort(&self, pivot: &mut PivotTable, members: &Members) {
        for (index, known) in members {
            let field = &mut pivot.fields[*index];
            let is_descending = match field.order {
                PivotOrder::Manual => continue,
                PivotOrder::Descending => true,
                PivotOrder::Ascending | PivotOrder::ByValue { .. } => false,
            };
            let places: HashMap<Key, usize> = known
                .iter()
                .enumerate()
                .map(|(place, own)| (Key::new(&self.value(own)), place))
                .collect();
            // Пустое значение стоит последним при любом порядке.
            field.items.sort_by_key(|item| {
                let place = places.get(&Key::new(&item.value)).copied();
                let place = place.unwrap_or(places.len());
                let place = match is_descending {
                    true => places.len() - place,
                    false => place,
                };
                (item.value.is_blank(), place)
            });
            // Порядок, который задан в модели, важнее списков месяцев.
            let values = known.iter().map(|own| self.value(own));
            let values = values.filter(|own| !own.is_blank());
            let ranks: Vec<Rank> = values.map(|own| Rank::new(&own)).collect();
            let is_plain = ranks.is_sorted_by(|a, b| a.compare(b, false).is_le());
            if is_plain && !pivot.ignores_lists {
                sort_by_list(&mut field.items, is_descending);
            }
        }
    }

    /// Видимые значения полей для запроса.
    fn filters(
        &self,
        pivot: &PivotTable,
        members: &Members,
        shown: &HashMap<usize, HashSet<usize>>,
    ) -> Vec<(ReportField, Vec<Scalar>)> {
        let mut output = Vec::new();
        for (index, items) in shown {
            let (Some(place), Some(known)) = (place(&self.fields[*index]), members.get(index))
            else {
                continue;
            };
            let items: HashSet<Key> = items
                .iter()
                .map(|at| Key::new(&pivot.fields[*index].items[*at].value))
                .collect();
            let values = known
                .iter()
                .filter(|own| items.contains(&Key::new(&self.value(own))))
                .cloned()
                .collect();
            output.push((place, values));
        }
        output
    }

    /// Отбирает группы по итогу меры: сначала мера считается по одному полю,
    /// затем прошедшие группы становятся обычным отбором.
    fn pick(
        &self,
        pivot: &PivotTable,
        members: &Members,
        shown: &mut HashMap<usize, HashSet<usize>>,
    ) -> Result<(), EditError> {
        for axis in [&pivot.rows, &pivot.columns] {
            for (depth, index) in axis.iter().enumerate() {
                let field = &pivot.fields[*index];
                let rule = field.rule.as_ref();
                let Some((rule, value)) = rule.and_then(|own| Some((own, own.value()?))) else {
                    continue;
                };
                let (Some(value), Some(place)) =
                    (pivot.values.get(value), place(&self.fields[*index]))
                else {
                    continue;
                };
                if depth > 0 {
                    return Err(EditError::Rule(INNER_RULE));
                }
                let query = PivotQuery {
                    rows: vec![place],
                    columns: Vec::new(),
                    filters: self.filters(pivot, members, shown),
                    values: vec![formula(&self.fields[value.field], value.total)],
                };
                let answer = self.cube.data().pivot(&query, self.stop);
                let answer = answer.map_err(|fault| model_error(&fault))?;
                let places: HashMap<Key, usize> = (0..)
                    .zip(&field.items)
                    .map(|(at, item)| (Key::new(&item.value), at))
                    .collect();
                let totals: Vec<(usize, Option<f64>)> = answer
                    .rows
                    .iter()
                    .zip(&answer.cells)
                    .filter_map(|(key, line)| {
                        let item = places.get(&Key::new(&self.value(key.first()?)))?;
                        let total = line.first().and_then(|cell| cell.first());
                        match total.map(|own| self.value(own)) {
                            Some(Value::Number(number)) => Some((*item, Some(number))),
                            _ => Some((*item, None)),
                        }
                    })
                    .collect();
                shown.insert(*index, rule.chosen(&totals));
            }
        }
        Ok(())
    }

    /// Считает группы на осях и меры в них.
    pub fn cube<'p>(
        &self,
        pivot: &'p PivotTable,
        members: &Members,
        rejected: &[Vec<bool>],
    ) -> Result<Cube<'p>, EditError> {
        let fields = |axis: &[usize]| -> Vec<ReportField> {
            axis.iter()
                .filter_map(|field| place(&self.fields[*field]))
                .collect()
        };
        let mut shown: HashMap<usize, HashSet<usize>> = HashMap::new();
        for (index, field) in pivot.fields.iter().enumerate() {
            let rejected = rejected.get(index).map_or(&[][..], Vec::as_slice);
            if field.is_filtered() || rejected.contains(&true) {
                let items = field.items.iter().enumerate();
                let items =
                    items.filter(|(at, item)| !item.is_hidden && rejected.get(*at) != Some(&true));
                shown.insert(index, items.map(|(at, _)| at).collect());
            }
        }
        self.pick(pivot, members, &mut shown)?;
        let filters = self.filters(pivot, members, &shown);
        let query = PivotQuery {
            rows: fields(&pivot.rows),
            columns: fields(&pivot.columns),
            filters,
            values: pivot
                .values
                .iter()
                .map(|value| formula(&self.fields[value.field], value.total))
                .collect(),
        };
        let answer = self
            .cube
            .data()
            .pivot(&query, self.stop)
            .map_err(|fault| model_error(&fault))?;
        let paths = |axis: &[usize], keys: &[Vec<Scalar>]| -> Vec<Vec<usize>> {
            let items: Vec<HashMap<Key, usize>> = axis
                .iter()
                .map(|field| {
                    let items = pivot.fields[*field].items.iter().enumerate();
                    items
                        .map(|(index, item)| (Key::new(&item.value), index))
                        .collect()
                })
                .collect();
            let path = |key: &Vec<Scalar>| {
                key.iter()
                    .zip(&items)
                    .map(|(own, items)| {
                        let place = items.get(&Key::new(&self.value(own)));
                        place.copied().unwrap_or_default()
                    })
                    .collect()
            };
            keys.iter().map(path).collect()
        };
        let rows = paths(&pivot.rows, &answer.rows);
        let columns = paths(&pivot.columns, &answer.columns);
        let mut totals: HashMap<Pair, Vec<Value>> = HashMap::new();
        for (row, line) in rows.iter().zip(&answer.cells) {
            for (column, cell) in columns.iter().zip(line) {
                let values = cell.iter().map(|own| self.value(own)).collect();
                totals.insert((row.clone(), column.clone()), values);
            }
        }
        let leaves = |paths: Vec<Vec<usize>>, depth: usize| -> Vec<Vec<usize>> {
            let is_leaf = |path: &Vec<usize>| depth > 0 && path.len() == depth;
            paths.into_iter().filter(is_leaf).collect()
        };
        Ok(Cube::ready(
            pivot,
            &leaves(rows, pivot.rows.len()),
            &leaves(columns, pivot.columns.len()),
            totals,
        ))
    }
}

impl Workbook {
    /// Числа складываются, остальное считается.
    pub(super) fn model_total(&self, field: &str) -> PivotTotal {
        let fields = self
            .snapshot
            .iter()
            .flat_map(|own| own.data().pivot_fields());
        let is_number = fields
            .filter(|own| name(own).to_lowercase() == field.to_lowercase())
            .any(|own| {
                let is_number = |own: &ModelField| match own {
                    ModelField::Column { is_number, .. } => *is_number,
                    ModelField::Measure { .. } => true,
                };
                is_number(&own)
            });
        match is_number {
            true => PivotTotal::Sum,
            false => PivotTotal::Count,
        }
    }

    /// Данные источника сводной. Модель берётся из снимка последнего обновления.
    pub(super) fn pivot_data<'s>(
        &self,
        source: &PivotSource,
        stop: Stop<'s>,
    ) -> Result<PivotData<'s>, EditError> {
        if *source != PivotSource::Model {
            return Ok(PivotData::Cells(Arc::new(self.records(source)?)));
        }
        let cube = self.snapshot.clone().ok_or(EditError::Rule(NOT_READ))?;
        Ok(PivotData::Model(ModelData {
            fields: Arc::new(cube.data().pivot_fields()),
            cube,
            stop,
        }))
    }
}
