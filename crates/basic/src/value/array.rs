//! Массивы.

use super::meter::{Charge, discard};
use super::{Kind, Value};
use crate::fault::Fault;

/// Больше измерений язык не допускает.
const MAX_DIMENSIONS: usize = 60;
/// Больше элементов в одном массиве не бывает: иначе кончится память.
const MAX_ITEMS: usize = 16_000_000;

#[derive(Debug)]
pub struct Array {
    pub(crate) kind: Kind,
    /// Нижняя и верхняя граница каждого измерения. Пусто — память ещё не
    /// выделена.
    bounds: Vec<(i32, i32)>,
    /// Первое измерение меняется быстрее, как в памяти Office.
    items: Vec<Value>,
    /// Размер можно менять.
    pub(crate) is_dynamic: bool,
    charge: Charge,
}

impl Array {
    pub(crate) fn empty(kind: Kind) -> Self {
        Self {
            kind,
            bounds: Vec::new(),
            items: Vec::new(),
            is_dynamic: true,
            charge: Charge::new(64),
        }
    }

    /// Новый массив. `blank` — начальное значение элемента.
    pub(crate) fn new(kind: Kind, bounds: Vec<(i32, i32)>, blank: &Value) -> Result<Self, Fault> {
        let count = count(&bounds)?;
        let charge = Charge::new(64 + count * size_of::<Value>());
        Ok(Self {
            kind,
            bounds,
            items: vec![blank.clone(); count],
            is_dynamic: true,
            charge,
        })
    }

    /// Одномерный массив из готовых значений.
    pub fn list(kind: Kind, first: i32, items: Vec<Value>) -> Self {
        let last = first.saturating_add(items.len() as i32 - 1);
        Self {
            kind,
            bounds: vec![(first, last)],
            charge: Charge::new(64 + items.len() * size_of::<Value>()),
            items,
            is_dynamic: true,
        }
    }

    /// Таблица с единицы, строки по порядку: так отдаёт значения диапазон.
    pub fn table(rows: usize, columns: usize, value: impl FnMut(usize, usize) -> Value) -> Self {
        Self::grid(1, (rows, columns), value)
    }

    /// Таблица, у которой счёт строк и столбцов идёт от `first`.
    pub fn grid(
        first: i32,
        (rows, columns): (usize, usize),
        mut value: impl FnMut(usize, usize) -> Value,
    ) -> Self {
        let mut items = Vec::with_capacity(rows * columns);
        for column in 0..columns {
            items.extend((0..rows).map(|row| value(row, column)));
        }
        Self {
            kind: Kind::Variant,
            bounds: vec![
                (first, first + rows as i32 - 1),
                (first, first + columns as i32 - 1),
            ],
            charge: Charge::new(64 + items.len() * size_of::<Value>()),
            items,
            is_dynamic: true,
        }
    }

    pub fn bounds(&self) -> &[(i32, i32)] {
        &self.bounds
    }

    pub fn items(&self) -> &[Value] {
        &self.items
    }

    fn position(&self, at: &[i32]) -> Result<usize, Fault> {
        if at.len() != self.bounds.len() || at.is_empty() {
            return Err(Fault::SUBSCRIPT);
        }
        let (mut position, mut step) = (0, 1);
        for (at, (first, last)) in at.iter().zip(&self.bounds) {
            if at < first || at > last {
                return Err(Fault::SUBSCRIPT);
            }
            position += (i64::from(*at) - i64::from(*first)) as usize * step;
            step *= (i64::from(*last) - i64::from(*first) + 1) as usize;
        }
        Ok(position)
    }

    pub fn get(&self, at: &[i32]) -> Result<&Value, Fault> {
        let position = self.position(at)?;
        self.items.get(position).ok_or(Fault::SUBSCRIPT)
    }

    pub(crate) fn get_mut(&mut self, at: &[i32]) -> Result<&mut Value, Fault> {
        let position = self.position(at)?;
        self.items.get_mut(position).ok_or(Fault::SUBSCRIPT)
    }

    /// `ReDim Preserve`: меняется только последняя граница.
    pub(crate) fn resize(&mut self, bounds: Vec<(i32, i32)>, blank: &Value) -> Result<(), Fault> {
        let count = count(&bounds)?;
        let last = bounds.len() - 1;
        let is_same = self.bounds.len() == bounds.len()
            && self.bounds[..last] == bounds[..last]
            && self.bounds[last].0 == bounds[last].0;
        if !is_same {
            return Err(Fault::SUBSCRIPT);
        }
        let extra = self.items.split_off(count.min(self.items.len()));
        discard(extra.into_iter());
        self.items.resize(count, blank.clone());
        self.bounds = bounds;
        self.charge.resize(64 + count * size_of::<Value>());
        Ok(())
    }

    /// `Erase`: постоянный массив очищается, динамический отдаёт память.
    pub(crate) fn erase(&mut self, blank: &Value) {
        let count = self.items.len();
        discard(std::mem::take(&mut self.items).into_iter());
        if self.is_dynamic {
            self.bounds.clear();
            self.charge.resize(64);
        } else {
            self.items = vec![blank.clone(); count];
        }
    }
}

fn count(bounds: &[(i32, i32)]) -> Result<usize, Fault> {
    if bounds.is_empty() || bounds.len() > MAX_DIMENSIONS {
        return Err(Fault::SUBSCRIPT);
    }
    let mut count = 1_usize;
    for (first, last) in bounds {
        let size = i64::from(*last) - i64::from(*first) + 1;
        let size = usize::try_from(size).ok().filter(|size| *size > 0);
        let size = size.ok_or(Fault::SUBSCRIPT)?;
        let next = count.checked_mul(size).filter(|own| *own <= MAX_ITEMS);
        count = next.ok_or(Fault::MEMORY)?;
    }
    Ok(count)
}

/// Копия нужна при первой правке общего массива.
impl Clone for Array {
    fn clone(&self) -> Self {
        Self {
            kind: self.kind.clone(),
            bounds: self.bounds.clone(),
            items: self.items.clone(),
            is_dynamic: self.is_dynamic,
            charge: Charge::new(64 + self.items.len() * size_of::<Value>()),
        }
    }
}

impl Drop for Array {
    fn drop(&mut self) {
        discard(self.items.drain(..));
    }
}
