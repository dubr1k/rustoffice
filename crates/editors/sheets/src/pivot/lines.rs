//! Строки и столбцы готовой сводной: какие значения полей стоят на каждой и
//! что в ней посчитано.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use ro_calc::Value;
use ro_calc::order::Rank;

use super::formula::Compiled;
use super::group::View;
use super::records::Key;
use super::relative::{Place, Relative};
use super::subtotal::Measure;
use super::total::Running;
use super::{PivotForm, PivotOrder, PivotShow, PivotTable, PivotTotal};
use crate::EditError;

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
    /// Номер значения. Ноль на той оси, где значений нет.
    pub value: usize,
    /// Заголовок группы, под которым идут строки её значений.
    #[serde(default)]
    pub is_title: bool,
    /// Своя функция итога группы.
    #[serde(default)]
    pub total: Option<PivotTotal>,
}

/// Записи, разложенные по значениям полей.
pub(super) struct Cube<'a> {
    pivot: &'a PivotTable,
    totals: Totals<'a>,
    /// Номер значения поля у каждой записи. Пусто у полей вне осей.
    places: Vec<Vec<usize>>,
    /// Записи, которые прошли отбор.
    passed: Vec<usize>,
    /// Записи столбцов, если они свои.
    across: Option<Vec<usize>>,
    /// Формулы значений, которые стоят на вычисляемых полях.
    formulas: Vec<Option<Compiled>>,
    rejected: Vec<Vec<bool>>,
}

/// Путь группы строк и путь группы столбцов.
pub(super) type Pair = (Vec<usize>, Vec<usize>);

/// Итог по пути строк, пути столбцов и номеру значения.
pub(super) type TotalAt<'t> = &'t dyn Fn(&[usize], &[usize], usize) -> Option<Value>;

/// То же для функции итога группы. `None` — функция самого значения.
type GroupTotal<'t> = &'t dyn Fn(Option<PivotTotal>, &[usize], &[usize], usize) -> Option<Value>;

/// Откуда берутся итоги.
enum Totals<'a> {
    Records(&'a View<'a>),
    /// Готовые ответы модели для каждой пары групп.
    Ready(HashMap<Pair, Vec<Value>>),
}

impl<'a> Cube<'a> {
    /// `rejected` — значения полей, которые убирает условие по подписи.
    pub fn new(
        pivot: &'a PivotTable,
        records: &'a View<'a>,
        rejected: Vec<Vec<bool>>,
    ) -> Result<Self, EditError> {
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
        let formulas: Result<Vec<_>, _> = pivot
            .values
            .iter()
            .map(|value| {
                let own = &pivot.fields[value.field];
                let formula = own.formula.as_ref();
                formula
                    .map(|_| Compiled::new(value.field, &pivot.fields))
                    .transpose()
            })
            .collect();
        let mut output = Self {
            pivot,
            totals: Totals::Records(records),
            places,
            passed: Vec::new(),
            across: None,
            formulas: formulas?,
            rejected,
        };
        let passed = output.filtered(None);
        let total = |records: &[usize], value: usize| output.total(true, &[], records, value);
        output.passed = pivot.sift(&output.places, passed, total);
        Ok(output)
    }

    /// Группы, которые уже посчитала модель. Отбор в них учтён.
    pub fn ready(
        pivot: &'a PivotTable,
        rows: &[Vec<usize>],
        columns: &[Vec<usize>],
        totals: HashMap<Pair, Vec<Value>>,
    ) -> Self {
        let count = rows.len() + columns.len();
        let mut places = vec![Vec::new(); pivot.fields.len()];
        for (axis, paths, start) in [
            (&pivot.rows, rows, 0),
            (&pivot.columns, columns, rows.len()),
        ] {
            for (depth, field) in axis.iter().enumerate() {
                let own: &mut Vec<usize> = &mut places[*field];
                own.resize(count, 0);
                for (at, path) in paths.iter().enumerate() {
                    own[start + at] = path[depth];
                }
            }
        }
        Self {
            pivot,
            totals: Totals::Ready(totals),
            places,
            passed: (0..rows.len()).collect(),
            across: Some((rows.len()..count).collect()),
            formulas: Vec::new(),
            rejected: Vec::new(),
        }
    }

    /// Записи, которые прошли отбор всех полей, кроме `spared`.
    fn filtered(&self, spared: Option<usize>) -> Vec<usize> {
        // Значения есть только у полей на осях и со срезом.
        let fields = self.pivot.fields.iter().enumerate();
        let filters: Vec<(usize, &super::PivotField)> = fields
            .filter(|(index, field)| {
                let has_rule = self.rejected.get(*index).is_some_and(|own| !own.is_empty());
                Some(*index) != spared && (field.is_filtered() || has_rule)
            })
            .collect();
        let is_shown = |record: &usize| {
            filters.iter().all(|(index, field)| {
                let place = self.places[*index][*record];
                let rejected = self.rejected.get(*index).and_then(|own| own.get(place));
                let item = field.items.get(place);
                item.is_none_or(|item| !item.is_hidden) && rejected != Some(&true)
            })
        };
        let count = match &self.totals {
            Totals::Records(records) => records.len(),
            Totals::Ready(_) => 0,
        };
        (0..count).filter(is_shown).collect()
    }

    /// Значения поля, у которых остались записи после отбора других полей.
    pub fn present(&self, field: usize) -> HashSet<usize> {
        if matches!(self.totals, Totals::Ready(_)) {
            return (0..self.pivot.fields[field].items.len()).collect();
        }
        let records = self.filtered(Some(field)).into_iter();
        let place = |record: usize| self.places[field].get(record).copied();
        records.filter_map(place).collect()
    }

    pub fn row_lines(&self) -> Vec<PivotLine> {
        let mut output = Vec::new();
        let own = self.pivot;
        let is_split = own.splits_rows();
        let count = if is_split { own.values.len() } else { 1 };
        if own.rows.is_empty() {
            // Пока поля не расставлены, показывать нечего.
            let is_empty = own.columns.is_empty() && own.values.is_empty();
            return match is_empty {
                true => output,
                false => (0..count)
                    .map(|value| PivotLine {
                        value,
                        ..PivotLine::default()
                    })
                    .collect(),
            };
        }
        self.walk(
            &self.pivot.rows,
            &self.passed,
            &mut Vec::new(),
            &mut |path, place| {
                let is_leaf = path.len() == self.pivot.rows.len() || self.is_collapsed(path);
                let has_header = self.pivot.form != PivotForm::Tabular;
                let mut push = |kind, total| {
                    output.extend((0..count).map(|value| PivotLine {
                        path: path.to_vec(),
                        kind,
                        value,
                        total,
                        is_title: false,
                    }));
                };
                match place {
                    Step::Before if is_split => {
                        // Числа стоят под заголовком, по строке на значение.
                        if is_leaf {
                            push(LineKind::Item, None);
                        }
                        if has_header {
                            let at = output.len() - if is_leaf { count } else { 0 };
                            let title = PivotLine {
                                path: path.to_vec(),
                                is_title: true,
                                ..PivotLine::default()
                            };
                            output.insert(at, title);
                        }
                    }
                    Step::Before if is_leaf || has_header => push(LineKind::Item, None),
                    Step::After if !is_leaf => {
                        let field = &self.pivot.fields[self.pivot.rows[path.len() - 1]];
                        let is_above = has_header && !is_split && !field.subtotal_below;
                        for total in field.totals_after(is_above) {
                            push(LineKind::Subtotal, total);
                        }
                    }
                    _ => {}
                }
            },
        );
        if self.pivot.column_totals {
            output.extend((0..count).map(|value| PivotLine {
                kind: LineKind::Grand,
                value,
                ..PivotLine::default()
            }));
        }
        output
    }

    pub fn column_lines(&self) -> Vec<PivotLine> {
        let mut output = Vec::new();
        let count = match self.pivot.splits_columns() {
            true => self.pivot.values.len(),
            false => 1,
        };
        let push = |output: &mut Vec<PivotLine>, path: &[usize], kind, total| {
            output.extend((0..count).map(|value| PivotLine {
                path: path.to_vec(),
                kind,
                value,
                total,
                is_title: false,
            }));
        };
        let columns = &self.pivot.columns;
        if columns.is_empty() {
            if self.pivot.values.is_empty() {
                return output;
            }
            push(&mut output, &[], LineKind::Item, None);
            return output;
        }
        self.walk(
            columns,
            self.across.as_ref().unwrap_or(&self.passed),
            &mut Vec::new(),
            &mut |path, place| {
                let is_leaf = path.len() == columns.len() || self.is_folded(columns, path);
                let field = &self.pivot.fields[columns[path.len() - 1]];
                match place {
                    Step::Before if is_leaf => push(&mut output, path, LineKind::Item, None),
                    Step::After if !is_leaf => {
                        for total in field.totals_after(false) {
                            push(&mut output, path, LineKind::Subtotal, total);
                        }
                    }
                    _ => {}
                }
            },
        );
        if self.pivot.row_totals {
            push(&mut output, &[], LineKind::Grand, None);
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
        visit: &mut impl FnMut(&[usize], Step),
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
            let is_rows = axis == self.pivot.rows;
            let mut totals: Vec<Rank> = Vec::with_capacity(groups.len());
            for (item, records) in groups.iter().enumerate() {
                path.push(item);
                totals.push(Rank::new(&self.total(is_rows, path, records, value)));
                path.pop();
            }
            order.sort_by(|a, b| {
                let known = totals[*a].compare(&totals[*b], descending);
                known.then(Ordering::Equal)
            });
        }
        for item in order {
            path.push(item);
            visit(path, Step::Before);
            if !self.is_folded(axis, path) {
                self.walk(axis, &groups[item], path, visit);
            }
            visit(path, Step::After);
            path.pop();
        }
    }

    fn total(&self, is_rows: bool, path: &[usize], records: &[usize], value: usize) -> Value {
        let source = match &self.totals {
            Totals::Records(source) => source,
            Totals::Ready(known) => {
                let pair = match is_rows {
                    true => (path.to_vec(), Vec::new()),
                    false => (Vec::new(), path.to_vec()),
                };
                let own = known.get(&pair).and_then(|own| own.get(value));
                return own.cloned().unwrap_or(Value::Blank);
            }
        };
        let sum = |field: usize, total: PivotTotal| {
            let mut running = Running::default();
            for record in records {
                running.add(source.value(field, *record));
            }
            running.total(total)
        };
        if let Some(formula) = self.formulas.get(value).and_then(Option::as_ref) {
            let sums = formula.fields.iter();
            let sums = sums.map(|field| sum(*field, PivotTotal::Sum)).collect();
            return formula.values(&[sums]).pop().unwrap_or(Value::Blank);
        }
        let value = &self.pivot.values[value];
        sum(value.field, value.total)
    }

    /// Значения готовой области по строкам.
    pub fn cells(&self, rows: &[PivotLine], columns: &[PivotLine]) -> Vec<Vec<Value>> {
        let values = &self.pivot.values;
        if values.is_empty() {
            return vec![vec![Value::Blank; columns.len()]; rows.len()];
        }
        let source = match &self.totals {
            Totals::Records(source) => source,
            Totals::Ready(known) => {
                return self.laid(rows, columns, &|_, down, over, value| {
                    let own = known.get(&(down.to_vec(), over.to_vec()))?;
                    own.get(value).cloned()
                });
            }
        };
        // Вычисляемому полю нужны суммы всех полей его формулы.
        let wanted: Vec<(usize, PivotTotal)> = values
            .iter()
            .enumerate()
            .flat_map(|(at, value)| match &self.formulas[at] {
                Some(formula) => {
                    let sums = formula.fields.iter();
                    sums.map(|field| (*field, PivotTotal::Sum)).collect()
                }
                None => vec![(value.field, value.total)],
            })
            .collect();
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
                        .or_insert_with(|| vec![Running::default(); wanted.len()]);
                    for (running, (field, _)) in cell.iter_mut().zip(&wanted) {
                        running.add(source.value(*field, *record));
                    }
                }
            }
        }
        let sides_of = [(&self.pivot.rows, rows), (&self.pivot.columns, columns)];
        let lines = sides_of
            .into_iter()
            .flat_map(|(axis, lines)| lines.iter().map(|line| self.pivot.measure(axis, line)));
        let own: HashSet<Option<PivotTotal>> = lines
            .filter_map(|measure| match measure {
                Measure::Own(total) => Some(Some(total)),
                _ => None,
            })
            .chain([None])
            .collect();
        let totals: HashMap<Option<PivotTotal>, _> = own
            .into_iter()
            .map(|own| (own, self.computed(&totals, &wanted, own)))
            .collect();
        // Без записей суммы равны нулю, и формула всё равно считается.
        let empty: Vec<Option<Value>> = self
            .formulas
            .iter()
            .map(|own| {
                let own = own.as_ref()?;
                own.values(&[vec![Value::Number(0.0); own.fields.len()]])
                    .pop()
            })
            .collect();
        self.laid(rows, columns, &|function, down, over, value| {
            let pair = (sides.0.find(down)?, sides.1.find(over)?);
            let known = totals.get(&function)?.get(&pair);
            let known = known.and_then(|own| own.get(value));
            known.or(empty[value].as_ref()).cloned()
        })
    }

    /// Итоги значений из накопленного по записям. Формула считается сразу для
    /// всех пар групп, своя функция группы на неё не действует.
    fn computed(
        &self,
        totals: &HashMap<(usize, usize), Vec<Running>>,
        wanted: &[(usize, PivotTotal)],
        function: Option<PivotTotal>,
    ) -> HashMap<(usize, usize), Vec<Value>> {
        let (pairs, totals): (Vec<_>, Vec<_>) = totals.iter().unzip();
        let mut output = vec![Vec::with_capacity(self.formulas.len()); pairs.len()];
        let mut at = 0;
        for formula in &self.formulas {
            let count = formula.as_ref().map_or(1, |own| own.fields.len());
            let sums = totals.iter().map(|own| {
                let own = own[at..at + count].iter().zip(&wanted[at..at + count]);
                own.map(|(running, (_, total))| match formula {
                    Some(_) => running.total(*total),
                    None => running.total(function.unwrap_or(*total)),
                })
                .collect::<Vec<_>>()
            });
            let values = match formula {
                Some(formula) => formula.values(&sums.collect::<Vec<_>>()),
                None => sums.filter_map(|mut own| own.pop()).collect(),
            };
            for (line, value) in output.iter_mut().zip(values) {
                line.push(value);
            }
            at += count;
        }
        pairs.into_iter().copied().zip(output).collect()
    }

    /// Раскладывает итоги по ячейкам. Доли берутся от итогов после отбора, даже
    /// если итоговые строки скрыты.
    fn laid(
        &self,
        rows: &[PivotLine],
        columns: &[PivotLine],
        totals: GroupTotal<'_>,
    ) -> Vec<Vec<Value>> {
        let values = &self.pivot.values;
        let shown = |(row, by_row): (&PivotLine, Measure),
                     (column, by_column): (&PivotLine, Measure)|
         -> Value {
            let Some(function) = by_row.cross(by_column) else {
                return Value::Blank;
            };
            let total =
                |down: &[usize], over: &[usize], value: usize| totals(function, down, over, value);
            let relative = Relative {
                pivot: self.pivot,
                rows,
                columns,
                total: &total,
            };
            let (down, over) = (row.path.as_slice(), column.path.as_slice());
            let value = self.pivot.value_at(row, column);
            let place = Place { down, over, value };
            if let Some(value) = relative.value(place) {
                return value;
            }
            let Some(own) = total(down, over, value) else {
                return Value::Blank;
            };
            let whole = match values[value].show {
                PivotShow::Index => {
                    let get = |r: &[usize], c: &[usize]| total(r, c, value).unwrap_or(Value::Blank);
                    return index(own, get(&[], &[]), get(down, &[]), get(&[], over));
                }
                PivotShow::PercentOfTotal => total(&[], &[], value),
                PivotShow::PercentOfColumn => total(&[], over, value),
                PivotShow::PercentOfRow => total(down, &[], value),
                _ => return own,
            };
            share(own, whole)
        };
        let measured = |axis: &[usize], lines: &[PivotLine]| -> Vec<Measure> {
            let lines = lines.iter();
            lines.map(|line| self.pivot.measure(axis, line)).collect()
        };
        let by_column = measured(&self.pivot.columns, columns);
        let by_row = measured(&self.pivot.rows, rows);
        rows.iter()
            .zip(by_row)
            .map(|row| {
                let columns = columns.iter().zip(by_column.iter().copied());
                columns.map(|column| shown(row, column)).collect()
            })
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
        // Доля пустой группы — ноль, как в Excel.
        (Value::Blank, Some(Value::Number(whole))) if whole != 0.0 => Value::Number(0.0),
        (own, _) => own,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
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
