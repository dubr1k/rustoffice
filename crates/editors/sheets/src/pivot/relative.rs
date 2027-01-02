//! Дополнительные вычисления: значение относительно другой группы того же поля,
//! нарастающий итог, место среди групп и доля родительской группы.

use ro_calc::{ErrorKind, Value};

use super::lines::{PivotLine, TotalAt};
use super::total::PivotShow;
use super::{PivotBase, PivotNeighbour, PivotTable, PivotValue};

/// Ячейка сводной: группа строки, группа столбца и номер значения.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub down: &'a [usize],
    pub over: &'a [usize],
    pub value: usize,
}

/// Базовое поле на оси.
struct Axis<'a> {
    is_row: bool,
    depth: usize,
    path: &'a [usize],
}

/// С какой группой сравнивать.
enum Target {
    Item(usize),
    /// Соседней группы нет: это первая или последняя.
    Edge,
    /// Такого значения у поля нет.
    Unknown,
}

pub(super) struct Relative<'a> {
    pub pivot: &'a PivotTable,
    pub rows: &'a [PivotLine],
    pub columns: &'a [PivotLine],
    pub total: TotalAt<'a>,
}

fn number(value: Option<&Value>) -> Result<Option<f64>, ErrorKind> {
    match value {
        Some(Value::Number(number)) => Ok(Some(*number)),
        Some(Value::Error(kind)) => Err(*kind),
        _ => Ok(None),
    }
}

fn ratio(top: f64, bottom: f64) -> Value {
    match bottom {
        0.0 => Value::Error(ErrorKind::Div0),
        bottom => Value::Number(top / bottom),
    }
}

impl<'a> Relative<'a> {
    /// Значение ячейки. `None` — такое вычисление считают в другом месте.
    pub fn value(&self, place: Place<'a>) -> Option<Value> {
        let own = &self.pivot.values[place.value];
        match own.show {
            PivotShow::PercentOfParentRow => Some(self.parent(place, true)),
            PivotShow::PercentOfParentColumn => Some(self.parent(place, false)),
            PivotShow::Percent
            | PivotShow::Difference
            | PivotShow::PercentDifference
            | PivotShow::RunningTotal
            | PivotShow::PercentOfRunningTotal
            | PivotShow::PercentOfParent
            | PivotShow::RankAscending
            | PivotShow::RankDescending => {
                Some(self.based(place, own).unwrap_or_else(Value::Error))
            }
            _ => None,
        }
    }

    fn at(&self, place: Place<'_>) -> Option<Value> {
        (self.total)(place.down, place.over, place.value)
    }

    /// Доля группы в той, что её содержит. Общий итог — сто процентов.
    fn parent(&self, place: Place<'a>, is_row: bool) -> Value {
        let cut = |path: &'a [usize]| &path[..path.len().saturating_sub(1)];
        let whole = match is_row {
            true => Place {
                down: cut(place.down),
                ..place
            },
            false => Place {
                over: cut(place.over),
                ..place
            },
        };
        let (own, whole) = (self.at(place), self.at(whole));
        match (number(own.as_ref()), number(whole.as_ref())) {
            (Err(kind), _) | (_, Err(kind)) => Value::Error(kind),
            (Ok(Some(own)), Ok(Some(whole))) => ratio(own, whole),
            _ => Value::Blank,
        }
    }

    fn based(&self, place: Place<'a>, own: &PivotValue) -> Result<Value, ErrorKind> {
        let base = own.base.as_ref().ok_or(ErrorKind::Na)?;
        let axis = self.axis(place, base).ok_or(ErrorKind::Na)?;
        // В итоге по всему полю сравнивать не с чем.
        let Some(item) = axis.path.get(axis.depth).copied() else {
            return Ok(Value::Blank);
        };
        if own.show == PivotShow::PercentOfParent {
            return self.within(place, &axis);
        }
        let siblings = self.siblings(&axis);
        if own.show.is_rank() {
            return self.rank(place, &axis, &siblings, own.show);
        }
        if matches!(
            own.show,
            PivotShow::RunningTotal | PivotShow::PercentOfRunningTotal
        ) {
            return self.running(place, &axis, &siblings, item, own.show);
        }
        let current = number(self.at(place).as_ref())?;
        let target = match self.target(base, &siblings, item) {
            Target::Item(target) => target,
            Target::Edge => return Ok(Value::Blank),
            Target::Unknown => return Err(ErrorKind::Na),
        };
        let other = number(self.moved(place, &axis, target).as_ref())?;
        if own.show == PivotShow::Percent {
            // Правила для пустых ячеек взяты из книги, которую сохранил Excel.
            return match (current, other) {
                (Some(current), Some(other)) => Ok(ratio(current, other)),
                (None, _) if item != target => Err(ErrorKind::Null),
                _ => Ok(Value::Blank),
            };
        }
        if item == target {
            return Ok(Value::Blank);
        }
        Ok(match (own.show, current, other) {
            (PivotShow::Difference, None, None) => Value::Blank,
            (PivotShow::Difference, current, other) => {
                Value::Number(current.unwrap_or(0.0) - other.unwrap_or(0.0))
            }
            (_, Some(current), Some(other)) => ratio(current - other, other),
            _ => Value::Error(ErrorKind::Null),
        })
    }

    /// Доля в итоге группы базового поля, в которую входит ячейка.
    fn within(&self, place: Place<'a>, axis: &Axis<'a>) -> Result<Value, ErrorKind> {
        let path = &axis.path[..=axis.depth];
        let whole = self.at(match axis.is_row {
            true => Place {
                down: path,
                ..place
            },
            false => Place {
                over: path,
                ..place
            },
        });
        let (own, whole) = (number(self.at(place).as_ref())?, number(whole.as_ref())?);
        Ok(match (own, whole) {
            (Some(own), Some(whole)) => ratio(own, whole),
            _ => Value::Blank,
        })
    }

    /// Место ячейки среди других групп базового поля.
    fn rank(
        &self,
        place: Place<'a>,
        axis: &Axis<'a>,
        siblings: &[usize],
        show: PivotShow,
    ) -> Result<Value, ErrorKind> {
        let Some(current) = number(self.at(place).as_ref())? else {
            return Ok(Value::Blank);
        };
        let mut ahead = Vec::new();
        for own in siblings {
            let Some(other) = number(self.moved(place, axis, *own).as_ref())? else {
                continue;
            };
            let is_ahead = match show {
                PivotShow::RankAscending => other < current,
                _ => other > current,
            };
            if is_ahead && !ahead.contains(&other) {
                ahead.push(other);
            }
        }
        Ok(Value::Number(ahead.len() as f64 + 1.0))
    }

    /// Сумма групп от первой до этой и её доля во всём поле.
    fn running(
        &self,
        place: Place<'a>,
        axis: &Axis<'a>,
        siblings: &[usize],
        item: usize,
        show: PivotShow,
    ) -> Result<Value, ErrorKind> {
        let (mut sum, mut until, mut has_any) = (0.0, 0.0, false);
        let mut is_passed = false;
        for own in siblings {
            if let Some(number) = number(self.moved(place, axis, *own).as_ref())? {
                sum += number;
                has_any |= !is_passed;
            }
            if *own == item {
                until = sum;
                is_passed = true;
            }
        }
        if !has_any {
            return Ok(Value::Blank);
        }
        Ok(match show {
            PivotShow::RunningTotal => Value::Number(until),
            _ => ratio(until, sum),
        })
    }

    fn axis(&self, place: Place<'a>, base: &PivotBase) -> Option<Axis<'a>> {
        let wanted = base.field.to_lowercase();
        let mut fields = self.pivot.fields.iter();
        let field = fields.position(|own| own.name.to_lowercase() == wanted)?;
        let sides = [
            (true, &self.pivot.rows, place.down),
            (false, &self.pivot.columns, place.over),
        ];
        sides.into_iter().find_map(|(is_row, axis, path)| {
            let depth = axis.iter().position(|own| *own == field)?;
            Some(Axis {
                is_row,
                depth,
                path,
            })
        })
    }

    /// Группы базового поля рядом с этой, в порядке показа.
    fn siblings(&self, axis: &Axis<'_>) -> Vec<usize> {
        let lines = if axis.is_row { self.rows } else { self.columns };
        let before = &axis.path[..axis.depth];
        let mut output = Vec::new();
        for line in lines {
            if line.path.starts_with(before)
                && let Some(item) = line.path.get(axis.depth)
                && !output.contains(item)
            {
                output.push(*item);
            }
        }
        output
    }

    fn target(&self, base: &PivotBase, siblings: &[usize], item: usize) -> Target {
        let at = siblings.iter().position(|own| *own == item);
        let near = |place: Option<usize>| match place.and_then(|at| siblings.get(at)) {
            Some(item) => Target::Item(*item),
            None => Target::Edge,
        };
        match &base.item {
            PivotNeighbour::Previous => near(at.and_then(|at| at.checked_sub(1))),
            PivotNeighbour::Next => near(at.map(|at| at + 1)),
            PivotNeighbour::Item(value) => {
                let wanted = base.field.to_lowercase();
                let mut fields = self.pivot.fields.iter();
                let field = fields.find(|own| own.name.to_lowercase() == wanted);
                let key = super::records::Key::new(value);
                let found = field.and_then(|own| {
                    let mut items = own.items.iter();
                    items.position(|own| super::records::Key::new(&own.value) == key)
                });
                found.map_or(Target::Unknown, Target::Item)
            }
        }
    }

    /// Итог той же ячейки для другой группы базового поля.
    fn moved(&self, place: Place<'_>, axis: &Axis<'_>, item: usize) -> Option<Value> {
        let mut path = axis.path.to_vec();
        path[axis.depth] = item;
        self.at(match axis.is_row {
            true => Place {
                down: &path,
                ..place
            },
            false => Place {
                over: &path,
                ..place
            },
        })
    }
}
