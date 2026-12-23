//! Строки и столбцы готовой сводной: какие значения полей стоят на каждой и
//! что в ней посчитано.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use ro_calc::Value;
use ro_calc::order::Rank;

use super::records::Key;
use super::total::Running;
use super::{PivotForm, PivotOrder, PivotRecords, PivotShow, PivotTable};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum LineKind {
    #[default]
    Item,
    /// Итог группы под ней или справа от неё.
    Subtotal,
    Grand,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PivotLine {
    /// Номера значений полей оси, начиная с внешнего.
    pub path: Vec<usize>,
    pub kind: LineKind,
    /// Номер значения. У строк всегда ноль.
    pub value: usize,
}

/// Записи, разложенные по значениям полей.
pub(super) struct Cube<'a> {
    pivot: &'a PivotTable,
    records: &'a PivotRecords,
    /// Номер значения поля у каждой записи. Пусто у полей вне осей.
    places: Vec<Vec<usize>>,
    /// Записи, которые прошли отбор.
    passed: Vec<usize>,
}

impl<'a> Cube<'a> {
    pub fn new(pivot: &'a PivotTable, records: &'a PivotRecords) -> Self {
        let places: Vec<Vec<usize>> = pivot
            .fields
            .iter()
            .zip(&records.columns)
            .map(|(field, column)| {
                if field.items.is_empty() {
                    return Vec::new();
                }
                let items = field.items.iter().enumerate();
                let known: HashMap<Key, usize> = items
                    .map(|(index, item)| (Key::new(&item.value), index))
                    .collect();
                let place = |value| known.get(&Key::new(value)).copied().unwrap_or_default();
                column.iter().map(place).collect()
            })
            .collect();
        let mut output = Self {
            pivot,
            records,
            places,
            passed: Vec::new(),
        };
        output.passed = output.filtered(None);
        output
    }

    /// Записи, которые прошли отбор всех полей, кроме `spared`.
    fn filtered(&self, spared: Option<usize>) -> Vec<usize> {
        // Значения есть только у полей на осях и со срезом.
        let fields = self.pivot.fields.iter().enumerate();
        let filters: Vec<(usize, &super::PivotField)> = fields
            .filter(|(index, field)| Some(*index) != spared && field.is_filtered())
            .collect();
        let is_shown = |record: &usize| {
            filters.iter().all(|(index, field)| {
                let item = field.items.get(self.places[*index][*record]);
                item.is_none_or(|item| !item.is_hidden)
            })
        };
        (0..self.records.len()).filter(is_shown).collect()
    }

    /// Значения поля, у которых остались записи после отбора других полей.
    pub fn present(&self, field: usize) -> HashSet<usize> {
        let records = self.filtered(Some(field)).into_iter();
        let place = |record: usize| self.places[field].get(record).copied();
        records.filter_map(place).collect()
    }

    pub fn row_lines(&self) -> Vec<PivotLine> {
        let mut output = Vec::new();
        let own = self.pivot;
        if own.rows.is_empty() {
            // Пока поля не расставлены, показывать нечего.
            let is_empty = own.columns.is_empty() && own.values.is_empty();
            return match is_empty {
                true => output,
                false => vec![PivotLine::default()],
            };
        }
        self.walk(
            &self.pivot.rows,
            &self.passed,
            &mut Vec::new(),
            &mut |path, place| {
                let is_leaf = path.len() == self.pivot.rows.len() || self.is_collapsed(path);
                let has_subtotal =
                    || self.pivot.fields[self.pivot.rows[path.len() - 1]].has_subtotal;
                let kind = match (place, self.pivot.form) {
                    (Place::Before, _) if is_leaf => LineKind::Item,
                    (Place::Before, PivotForm::Compact | PivotForm::Outline) => LineKind::Item,
                    (Place::After, PivotForm::Tabular) if !is_leaf && has_subtotal() => {
                        LineKind::Subtotal
                    }
                    _ => return,
                };
                output.push(PivotLine {
                    path: path.to_vec(),
                    kind,
                    value: 0,
                });
            },
        );
        if self.pivot.column_totals {
            output.push(PivotLine {
                kind: LineKind::Grand,
                ..PivotLine::default()
            });
        }
        output
    }

    pub fn column_lines(&self) -> Vec<PivotLine> {
        let mut output = Vec::new();
        let count = self.pivot.values.len().max(1);
        let push = |output: &mut Vec<PivotLine>, path: &[usize], kind| {
            output.extend((0..count).map(|value| PivotLine {
                path: path.to_vec(),
                kind,
                value,
            }));
        };
        let columns = &self.pivot.columns;
        if columns.is_empty() {
            if self.pivot.values.is_empty() {
                return output;
            }
            push(&mut output, &[], LineKind::Item);
            return output;
        }
        self.walk(
            columns,
            &self.passed,
            &mut Vec::new(),
            &mut |path, place| {
                let is_leaf = path.len() == columns.len() || self.is_folded(columns, path);
                let field = &self.pivot.fields[columns[path.len() - 1]];
                match place {
                    Place::Before if is_leaf => push(&mut output, path, LineKind::Item),
                    Place::After if !is_leaf && field.has_subtotal => {
                        push(&mut output, path, LineKind::Subtotal)
                    }
                    _ => {}
                }
            },
        );
        if self.pivot.row_totals {
            push(&mut output, &[], LineKind::Grand);
        }
        output
    }

    fn is_collapsed(&self, path: &[usize]) -> bool {
        self.is_folded(&self.pivot.rows, path)
    }

    fn is_folded(&self, axis: &[usize], path: &[usize]) -> bool {
        let last = path.len().checked_sub(1);
        let item = last.and_then(|at| self.pivot.fields[axis[at]].items.get(path[at]));
        item.is_some_and(|item| item.is_collapsed)
    }

    /// Обходит группы оси по порядку показа.
    fn walk(
        &self,
        axis: &[usize],
        records: &[usize],
        path: &mut Vec<usize>,
        visit: &mut impl FnMut(&[usize], Place),
    ) {
        let Some(field) = axis.get(path.len()) else {
            return;
        };
        let mut groups = vec![Vec::new(); self.pivot.fields[*field].items.len()];
        for record in records {
            groups[self.places[*field][*record]].push(*record);
        }
        let mut order: Vec<usize> = (0..groups.len())
            .filter(|item| !groups[*item].is_empty())
            .collect();
        if let PivotOrder::ByValue { value, descending } = self.pivot.fields[*field].order
            && value < self.pivot.values.len()
        {
            let totals: Vec<Rank> = groups
                .iter()
                .map(|records| Rank::new(&self.total(records, value)))
                .collect();
            order.sort_by(|a, b| {
                let known = totals[*a].compare(&totals[*b], descending);
                known.then(Ordering::Equal)
            });
        }
        for item in order {
            path.push(item);
            visit(path, Place::Before);
            if !self.is_folded(axis, path) {
                self.walk(axis, &groups[item], path, visit);
            }
            visit(path, Place::After);
            path.pop();
        }
    }

    fn total(&self, records: &[usize], value: usize) -> Value {
        let value = &self.pivot.values[value];
        let mut running = Running::default();
        for record in records {
            running.add(&self.records.columns[value.field][*record]);
        }
        running.total(value.total)
    }

    /// Значения готовой области по строкам.
    pub fn cells(&self, rows: &[PivotLine], columns: &[PivotLine]) -> Vec<Vec<Value>> {
        let values = &self.pivot.values;
        if values.is_empty() {
            return vec![vec![Value::Blank; columns.len()]; rows.len()];
        }
        let sides = (Side::new(rows), Side::new(columns));
        let mut totals: HashMap<(usize, usize), Vec<Running>> = HashMap::new();
        // Обе оси имеют постоянную глубину. Буферы нужны только на время
        // обработки записи, поэтому переиспользуем их на всём источнике.
        let mut path = Vec::with_capacity(self.pivot.rows.len().max(self.pivot.columns.len()));
        let mut across = Vec::with_capacity(self.pivot.columns.len() + 1);
        for record in &self.passed {
            let place = |field: &usize| self.places[*field][*record];
            path.clear();
            path.extend(self.pivot.columns.iter().map(place));
            across.clear();
            across.extend(sides.1.covering(&path));
            path.clear();
            path.extend(self.pivot.rows.iter().map(place));
            for down in sides.0.covering(&path) {
                for over in &across {
                    let cell = totals
                        .entry((down, *over))
                        .or_insert_with(|| vec![Running::default(); values.len()]);
                    for (running, value) in cell.iter_mut().zip(values) {
                        running.add(&self.records.columns[value.field][*record]);
                    }
                }
            }
        }
        let total = |row: usize, column: usize, value: usize| {
            let cell = totals.get(&(row, column))?;
            Some(cell[value].total(values[value].total))
        };
        let shown = |row: &PivotLine, column: &PivotLine| -> Value {
            let is_group = row.kind == LineKind::Item
                && row.path.len() < self.pivot.rows.len()
                && !self.is_collapsed(&row.path);
            let is_blank = is_group
                && row
                    .path
                    .len()
                    .checked_sub(1)
                    .is_some_and(|at| !self.pivot.fields[self.pivot.rows[at]].has_subtotal);
            if is_blank {
                return Value::Blank;
            }
            let (Some(down), Some(over)) = (sides.0.find(&row.path), sides.1.find(&column.path))
            else {
                return Value::Blank;
            };
            let Some(own) = total(down, over, column.value) else {
                return Value::Blank;
            };
            let whole = match values[column.value].show {
                PivotShow::Value => return own,
                PivotShow::Index => {
                    let get = |r, c| total(r, c, column.value).unwrap_or(Value::Blank);
                    return index(own, get(0, 0), get(down, 0), get(0, over));
                }
                PivotShow::PercentOfTotal => total(0, 0, column.value),
                PivotShow::PercentOfColumn => total(0, over, column.value),
                PivotShow::PercentOfRow => total(down, 0, column.value),
            };
            share(own, whole)
        };
        rows.iter()
            .map(|row| columns.iter().map(|column| shown(row, column)).collect())
            .collect()
    }
}

/// Индекс Excel сравнивает долю группы в строке с долей всего столбца.
/// Берём итоги после отбора, даже если итоговые строки скрыты.
fn index(own: Value, grand: Value, row: Value, column: Value) -> Value {
    let numbers = [own, grand, row, column];
    let [
        Value::Number(x),
        Value::Number(g),
        Value::Number(r),
        Value::Number(c),
    ] = numbers
    else {
        return numbers
            .into_iter()
            .find(|value| matches!(value, Value::Error(_)))
            .unwrap_or(Value::Blank);
    };
    if r == 0.0 || c == 0.0 {
        return Value::Error(ro_calc::ErrorKind::Div0);
    }
    // Делим до умножения, чтобы не переполнять произведение больших сумм.
    let result = (x / r) * (g / c);
    if result.is_finite() {
        Value::Number(result)
    } else {
        Value::Error(ro_calc::ErrorKind::Num)
    }
}

fn share(own: Value, whole: Option<Value>) -> Value {
    match (own, whole) {
        (Value::Number(own), Some(Value::Number(whole))) if whole != 0.0 => {
            Value::Number(own / whole)
        }
        (Value::Number(_), Some(Value::Number(_))) => Value::Error(ro_calc::ErrorKind::Div0),
        (_, Some(error @ Value::Error(_))) => error,
        (own, _) => own,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Before,
    After,
}

/// Разные группы одной оси. Под номером ноль — вся ось.
struct Side {
    known: HashMap<Vec<usize>, usize>,
}

impl Side {
    fn new(lines: &[PivotLine]) -> Self {
        let mut known = HashMap::from([(Vec::new(), 0)]);
        for line in lines {
            let next = known.len();
            known.entry(line.path.clone()).or_insert(next);
        }
        Self { known }
    }

    fn find(&self, path: &[usize]) -> Option<usize> {
        self.known.get(path).copied()
    }

    /// Группы, в которые входит запись.
    fn covering(&self, path: &[usize]) -> impl Iterator<Item = usize> {
        (0..=path.len()).filter_map(|depth| self.find(&path[..depth]))
    }
}
