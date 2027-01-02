use std::sync::Arc;

use ro_i18n::Language;

use super::Evaluator;
use crate::address::{Area, CellKey};
use crate::coerce;
use crate::value::{Array, ErrorKind, Value};

/// Аргументы вызова и удобный доступ к ним. Через этот тип написаны все функции.
pub(crate) struct Call<'e, 'b> {
    pub evaluator: &'e mut Evaluator<'b>,
    arguments: &'e [Value],
}

impl<'e, 'b> Call<'e, 'b> {
    pub(super) fn new(evaluator: &'e mut Evaluator<'b>, arguments: &'e [Value]) -> Self {
        Self {
            evaluator,
            arguments,
        }
    }

    pub fn len(&self) -> usize {
        self.arguments.len()
    }

    pub fn language(&self) -> Language {
        self.evaluator.language()
    }

    /// Ячейка, в которой стоит формула.
    pub fn home(&self) -> CellKey {
        self.evaluator.home
    }

    /// Аргумент без преобразований. За пределами списка — `Missing`.
    pub fn raw(&self, index: usize) -> &Value {
        self.arguments.get(index).unwrap_or(&Value::Missing)
    }

    /// Аргумент не передан или пропущен между разделителями.
    pub fn is_missing(&self, index: usize) -> bool {
        matches!(self.raw(index), Value::Missing)
    }

    /// Одно значение: ссылка читается, из массива берётся первый элемент.
    pub fn value(&mut self, index: usize) -> Value {
        let value = self.raw(index).clone();
        match value {
            Value::Reference(_) | Value::Array(_) => self.evaluator.first_cell(value),
            other => other,
        }
    }

    pub fn number(&mut self, index: usize) -> Result<f64, ErrorKind> {
        let value = self.value(index);
        coerce::to_number(&value, self.language())
    }

    pub fn number_or(&mut self, index: usize, default: f64) -> Result<f64, ErrorKind> {
        if self.is_missing(index) {
            Ok(default)
        } else {
            self.number(index)
        }
    }

    /// Число с отброшенной дробной частью.
    pub fn integer(&mut self, index: usize) -> Result<i64, ErrorKind> {
        let number = self.number(index)?;
        // Погрешность вроде 2.9999999999999996 не должна терять единицу.
        let nearest = number.round();
        let whole = if coerce::same_number(number, nearest) {
            nearest
        } else {
            number.trunc()
        };
        if whole.abs() < 9e15 {
            Ok(whole as i64)
        } else {
            Err(ErrorKind::Num)
        }
    }

    pub fn integer_or(&mut self, index: usize, default: i64) -> Result<i64, ErrorKind> {
        if self.is_missing(index) {
            Ok(default)
        } else {
            self.integer(index)
        }
    }

    pub fn text(&mut self, index: usize) -> Result<Arc<str>, ErrorKind> {
        let value = self.value(index);
        coerce::to_text(&value, self.language())
    }

    pub fn bool(&mut self, index: usize) -> Result<bool, ErrorKind> {
        let value = self.value(index);
        coerce::to_bool(&value, self.language())
    }

    pub fn bool_or(&mut self, index: usize, default: bool) -> Result<bool, ErrorKind> {
        if self.is_missing(index) {
            Ok(default)
        } else {
            self.bool(index)
        }
    }

    /// Весь аргумент массивом. Одиночное значение становится массивом 1×1.
    pub fn array(&mut self, index: usize) -> Result<Arc<Array>, ErrorKind> {
        match self.raw(index).clone() {
            Value::Array(array) => Ok(array),
            Value::Reference(areas) => match areas.as_ref() {
                [area] => self.evaluator.array_of(*area).map(Arc::new),
                _ => Err(ErrorKind::Value),
            },
            Value::Error(kind) => Err(kind),
            Value::Missing => Err(ErrorKind::Value),
            other => Ok(Arc::new(Array::filled(1, 1, other))),
        }
    }

    /// Все числа массива. Пустые ячейки, текст и логические дают #VALUE!.
    pub fn number_matrix(&mut self, index: usize) -> Result<(usize, usize, Vec<f64>), ErrorKind> {
        let array = self.array(index)?;
        let mut output = Vec::with_capacity(array.len());
        for cell in array.cells() {
            match cell {
                Value::Number(number) => output.push(*number),
                Value::Error(kind) => return Err(*kind),
                _ => return Err(ErrorKind::Value),
            }
        }
        Ok((array.rows(), array.columns(), output))
    }

    /// Области аргумента-ссылки.
    pub fn areas(&self, index: usize) -> Result<Arc<[Area]>, ErrorKind> {
        match self.raw(index) {
            Value::Reference(areas) => Ok(Arc::clone(areas)),
            Value::Error(kind) => Err(*kind),
            _ => Err(ErrorKind::Value),
        }
    }

    pub fn area(&self, index: usize) -> Result<Area, ErrorKind> {
        match self.areas(index)?.as_ref() {
            [area] => Ok(*area),
            _ => Err(ErrorKind::Value),
        }
    }

    /// Обходит значения аргумента. Второй параметр — прямое значение, а не ячейка.
    /// Пустые ячейки диапазонов пропускаются.
    pub fn visit(
        &mut self,
        index: usize,
        action: impl FnMut(&Value, bool) -> Result<(), ErrorKind>,
    ) -> Result<(), ErrorKind> {
        self.walk(index, false, action)
    }

    /// Как `visit`, но диапазон читается построчно.
    pub fn visit_by_rows(
        &mut self,
        index: usize,
        action: impl FnMut(&Value, bool) -> Result<(), ErrorKind>,
    ) -> Result<(), ErrorKind> {
        self.walk(index, true, action)
    }

    fn walk(
        &mut self,
        index: usize,
        by_rows: bool,
        mut action: impl FnMut(&Value, bool) -> Result<(), ErrorKind>,
    ) -> Result<(), ErrorKind> {
        match self.raw(index).clone() {
            Value::Reference(areas) => {
                for area in areas.iter() {
                    let mut failure = None;
                    let step = |_, value: &Value| match action(value, false) {
                        Ok(()) => true,
                        Err(kind) => {
                            failure = Some(kind);
                            false
                        }
                    };
                    match by_rows {
                        true => self.evaluator.for_each_by_rows(*area, step),
                        false => self.evaluator.for_each(*area, step),
                    };
                    if let Some(kind) = failure {
                        return Err(kind);
                    }
                }
                Ok(())
            }
            Value::Array(array) => array
                .cells()
                .iter()
                .try_for_each(|cell| action(cell, false)),
            other => action(&other, true),
        }
    }

    /// Числа по правилам SUM и AVERAGE: в диапазонах учитываются только числа,
    /// прямые аргументы преобразуются.
    pub fn visit_numbers(
        &mut self,
        from: usize,
        mut action: impl FnMut(f64),
    ) -> Result<(), ErrorKind> {
        let language = self.language();
        for index in from..self.len() {
            self.visit(index, |value, direct| {
                match value {
                    Value::Number(number) => action(*number),
                    Value::Error(kind) => return Err(*kind),
                    other if direct => action(coerce::to_number(other, language)?),
                    _ => {}
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    pub fn numbers(&mut self, from: usize) -> Result<Vec<f64>, ErrorKind> {
        let mut output = Vec::new();
        self.visit_numbers(from, |number| output.push(number))?;
        Ok(output)
    }

    /// Числа одного аргумента.
    pub fn numbers_in(&mut self, index: usize) -> Result<Vec<f64>, ErrorKind> {
        self.numbers_of(index, false)
    }

    /// Платежи одного аргумента в порядке, в котором их читает Excel.
    pub fn flows_in(&mut self, index: usize) -> Result<Vec<f64>, ErrorKind> {
        self.numbers_of(index, true)
    }

    fn numbers_of(&mut self, index: usize, by_rows: bool) -> Result<Vec<f64>, ErrorKind> {
        let language = self.language();
        let mut output = Vec::new();
        self.walk(index, by_rows, |value, direct| {
            match value {
                Value::Number(number) => output.push(*number),
                Value::Error(kind) => return Err(*kind),
                other if direct => output.push(coerce::to_number(other, language)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(output)
    }

    /// Числа по правилам функций с буквой A: текст считается нулём, TRUE — единицей.
    pub fn numbers_a(&mut self, from: usize) -> Result<Vec<f64>, ErrorKind> {
        let language = self.language();
        let mut output = Vec::new();
        for index in from..self.len() {
            // Логические значения учитываются в ячейках, но не в массиве.
            let is_array = matches!(self.raw(index), Value::Array(_));
            self.visit(index, |value, direct| {
                match value {
                    Value::Number(number) => output.push(*number),
                    Value::Bool(_) if is_array => {}
                    Value::Bool(flag) => output.push(f64::from(u8::from(*flag))),
                    Value::Error(kind) => return Err(*kind),
                    Value::Text(_) if !direct => output.push(0.0),
                    Value::Blank if !direct => {}
                    other => output.push(coerce::to_number(other, language)?),
                }
                Ok(())
            })?;
        }
        Ok(output)
    }

    /// Пары чисел из двух массивов одного размера. Пара пропускается, если хотя
    /// бы одно значение не число.
    pub fn pairs(&mut self, first: usize, second: usize) -> Result<Vec<(f64, f64)>, ErrorKind> {
        let a = self.array(first)?;
        let b = self.array(second)?;
        if a.len() != b.len() {
            return Err(ErrorKind::Na);
        }
        let mut output = Vec::with_capacity(a.len());
        for (a, b) in a.cells().iter().zip(b.cells()) {
            match (a, b) {
                (Value::Error(kind), _) | (_, Value::Error(kind)) => return Err(*kind),
                (Value::Number(a), Value::Number(b)) => output.push((*a, *b)),
                _ => {}
            }
        }
        Ok(output)
    }

    /// Вызывает переданную функцию-значение.
    pub fn invoke(&mut self, index: usize, arguments: Vec<Value>) -> Value {
        let callee = self.raw(index).clone();
        let value = self.evaluator.invoke(&callee, arguments);
        self.evaluator.dereference(value)
    }

    /// Следующее случайное число в диапазоне от 0 до 1.
    pub fn random(&mut self) -> f64 {
        // SplitMix64: простой генератор с хорошим распределением.
        let state = self
            .evaluator
            .random
            .get()
            .wrapping_add(0x9E37_79B9_7F4A_7C15);
        self.evaluator.random.set(state);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        (mixed >> 11) as f64 / (1u64 << 53) as f64
    }
}
