//! Вычисление одного выражения.

mod call;
mod cube;
mod lambda;
mod operators;
pub(crate) use operators::power;
mod references;
pub(crate) use references::range_of;
mod special;

pub(crate) use call::Call;
pub use lambda::Lambda;
pub(crate) use lambda::Scope;

use std::cell::Cell as Slot;
use std::sync::Arc;

use ro_i18n::Language;

use crate::address::CellKey;
use crate::book::Book;
use crate::catalog;
use crate::functions::{self, Class};
use crate::syntax::Expr;
use crate::value::{Array, ErrorKind, Value};

/// Предел вложенности вычислений. Рекурсия LAMBDA глубже даёт #NUM!, как в Excel.
const MAX_DEPTH: usize = 6_000;
/// Предел размера промежуточного массива.
pub(crate) const MAX_ARRAY: usize = 5_000_000;

/// Профиль Excel для зависимых от платформы текстовых функций и форматов.
/// Выбирается при открытии, в самой книге не хранится.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextPlatform {
    #[default]
    Windows,
    Mac,
}

impl TextPlatform {
    pub(crate) fn russian_mac(self, language: Language) -> bool {
        self == Self::Mac && language == Language::Russian
    }

    pub(crate) fn group_mark(self, language: Language) -> char {
        match language {
            Language::English => ',',
            Language::Russian if self == Self::Mac => ' ',
            Language::Russian => '\u{A0}',
        }
    }
}

/// Внешние величины, от которых зависит результат. Передаются явно, чтобы
/// расчёт можно было повторить.
#[derive(Debug, Clone, PartialEq)]
pub struct Environment {
    /// Текущие дата и время в системе 1900, местное время.
    pub now: f64,
    /// Начальное значение генератора случайных чисел.
    pub seed: u64,
    pub language: Language,
    pub platform: TextPlatform,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            now: 0.0,
            seed: 0x9E37_79B9_7F4A_7C15,
            language: Language::English,
            platform: TextPlatform::default(),
        }
    }
}

/// Итог вычисления вместе с обстоятельствами, важными для пересчёта.
#[derive(Debug)]
pub(crate) struct Outcome {
    pub value: Value,
    /// Понадобилась ячейка, которая сама ещё не вычислена.
    pub pending: Option<CellKey>,
    /// Функция, которую движок не умеет вычислять.
    pub unsupported: Option<String>,
    /// Использовано значение, которое нельзя считать свежим.
    pub uncertain: bool,
}

pub(crate) struct Evaluator<'a> {
    pub book: &'a Book,
    pub home: CellKey,
    /// Диапазоны читаются массивами, а не через неявное пересечение.
    array_mode: bool,
    /// Формула введена обычным способом, не как формула массива.
    is_ordinary: bool,
    /// Вычисляется формула самой ячейки `home`: её области известны книге.
    is_own: bool,
    /// Выражение стоит на месте одного значения: это аргумент-число или слагаемое.
    wants_value: bool,
    /// Читать ли число вместе с его форматом и полями. Обычным функциям нужно
    /// само число.
    keeps_rich: bool,
    /// Такие числа уже встретились: до этого искать их в массивах незачем.
    seen_rich: bool,
    scope: Option<Arc<Scope>>,
    depth: usize,
    pub(crate) random: Slot<u64>,
    pub(super) pending: Option<CellKey>,
    pub(super) unsupported: Option<String>,
    pub(super) uncertain: bool,
}

/// Вычисляет функцию листа над готовыми значениями, без книги и ссылок. Её
/// зовёт DAX, чтобы финансовые и статистические функции давали те же числа.
pub fn worksheet_function(name: &str, arguments: Vec<Value>) -> Value {
    static EMPTY: std::sync::LazyLock<Book> = std::sync::LazyLock::new(Book::new);
    let Some(spec) = functions::find(name) else {
        return Value::Error(ErrorKind::Name);
    };
    let home = CellKey::new(crate::address::SheetId(0), crate::address::Cell::new(0, 0));
    let mut evaluator = Evaluator::new(&EMPTY, home, true);
    evaluator.apply(spec, arguments).plain()
}

impl<'a> Evaluator<'a> {
    /// Вычислитель формулы, которая стоит в ячейке `home`.
    pub fn of_cell(book: &'a Book, home: CellKey, array_mode: bool) -> Self {
        Self {
            is_own: true,
            ..Self::new(book, home, array_mode)
        }
    }

    pub fn new(book: &'a Book, home: CellKey, array_mode: bool) -> Self {
        let place = (u64::from(home.sheet.0) << 40)
            ^ (u64::from(home.cell.row) << 14)
            ^ u64::from(home.cell.column);
        Self {
            book,
            home,
            array_mode,
            is_ordinary: !array_mode,
            is_own: false,
            wants_value: false,
            keeps_rich: true,
            seen_rich: false,
            scope: None,
            depth: 0,
            random: Slot::new(book.environment.seed ^ place.wrapping_mul(0xBF58_476D_1CE4_E5B9)),
            pending: None,
            unsupported: None,
            uncertain: false,
        }
    }

    pub fn run(mut self, expr: &Expr) -> Outcome {
        let raw = self.eval(expr);
        let value = self.finish(raw, expr);
        Outcome {
            value,
            pending: self.pending,
            unsupported: self.unsupported,
            uncertain: self.uncertain,
        }
    }

    /// Обычная формула: массив в ней виден только первым значением.
    pub(crate) fn is_legacy(&self) -> bool {
        !self.array_mode
    }

    pub fn language(&self) -> Language {
        self.book.environment.language
    }

    /// Приводит результат к виду, который может храниться в ячейке.
    fn finish(&mut self, value: Value, expr: &Expr) -> Value {
        let value = self.dereference(value);
        match value {
            Value::Blank | Value::Missing => Value::Number(0.0),
            Value::Lambda(_) => Value::Error(ErrorKind::Calc),
            Value::Number(number) => Value::Number(operators::snap_to_zero(number, expr, self)),
            Value::Array(array) if array.is_empty() => Value::Error(ErrorKind::Calc),
            Value::Array(array) if !self.array_mode => match array.get(0, 0) {
                Value::Blank => Value::Number(0.0),
                first => first.clone(),
            },
            Value::Array(array) => Value::array(array.map(|cell| match cell {
                Value::Blank | Value::Missing => Value::Number(0.0),
                Value::Array(_) | Value::Reference(_) | Value::Lambda(_) => {
                    Value::Error(ErrorKind::Calc)
                }
                other => other.clone(),
            })),
            other => other,
        }
    }

    pub(super) fn eval(&mut self, expr: &Expr) -> Value {
        if self.pending.is_some() {
            return Value::Blank;
        }
        self.depth += 1;
        let value = if self.depth > MAX_DEPTH {
            Value::Error(ErrorKind::Num)
        } else {
            self.dispatch(expr)
        };
        self.depth -= 1;
        value
    }

    fn dispatch(&mut self, expr: &Expr) -> Value {
        match expr {
            Expr::Number(number) => Value::Number(*number),
            Expr::Text(text) => Value::text(text),
            Expr::Bool(value) => Value::Bool(*value),
            Expr::Error(kind) => Value::Error(*kind),
            Expr::Missing => Value::Missing,
            Expr::Array(literal) => Value::array(Array::new(
                literal.rows,
                literal.columns,
                literal.cells.clone(),
            )),
            Expr::Reference(reference) => self.reference(reference),
            Expr::BrokenReference(_) => Value::Error(ErrorKind::Ref),
            Expr::Unparsed(text) => self.unsupported(text),
            Expr::Name { sheets, name } => self.name(sheets.as_ref(), name),
            Expr::Function(name) => Value::Lambda(Arc::new(Lambda::Builtin(name))),
            Expr::Structured(reference) => self.structured(reference),
            Expr::Unary(op, inner) => {
                let value = self.operand(|own| own.eval(inner));
                self.unary(*op, value)
            }
            Expr::Percent(inner) => {
                let value = self.operand(|own| own.eval(inner));
                self.percent(value)
            }
            Expr::Binary(op, left, right) => self.operand(|own| own.binary(*op, left, right)),
            Expr::Call(name, arguments) => self.call(name, arguments),
            Expr::Invoke(callee, arguments) => {
                let name = match callee.as_ref() {
                    Expr::Name { sheets, name } => Some((sheets, name)),
                    _ => None,
                };
                let callee = self.eval(callee);
                // Неизвестная функция: надстройка, макрос или опечатка.
                if let (Some((_, name)), Value::Error(ErrorKind::Name)) = (name, &callee) {
                    return self.unsupported(name);
                }
                let arguments = arguments
                    .iter()
                    .map(|argument| self.eval(argument))
                    .collect();
                self.invoke(&callee, arguments)
            }
            Expr::Paren(inner) => self.eval(inner),
            Expr::Implicit(inner) => {
                let value = self.eval(inner);
                self.intersect(value)
            }
            Expr::Spill(inner) => {
                let value = self.eval(inner);
                self.spill(&value)
            }
        }
    }

    /// Вычисляет слагаемое: на его месте ожидается одно значение.
    fn operand<T>(&mut self, action: impl FnOnce(&mut Self) -> T) -> T {
        let previous = std::mem::replace(&mut self.wants_value, true);
        let result = action(self);
        self.wants_value = previous;
        result
    }

    /// Выполняет вычисление в режиме массива и возвращает прежний режим.
    fn in_array_mode<T>(&mut self, action: impl FnOnce(&mut Self) -> T) -> T {
        let previous = std::mem::replace(&mut self.array_mode, true);
        let result = action(self);
        self.array_mode = previous;
        result
    }

    /// Выключает режим массива, если формула введена обычным способом.
    pub(super) fn as_ordinary<T>(&mut self, action: impl FnOnce(&mut Self) -> T) -> T {
        let previous = self.array_mode;
        self.array_mode = previous && !self.is_ordinary;
        let result = action(self);
        self.array_mode = previous;
        result
    }

    /// Условие ЕСЛИ. Диапазон в условии обычной формулы даёт одну свою ячейку
    /// даже внутри СУММПРОИЗВ: поэтому Excel требует для такого выбора формулу
    /// массива. Готовый массив из функции раскладывается в СУММ(ЕСЛИ(…)), но не
    /// там, где нужно одно значение: СУММ(ABS(ЕСЛИ(…))). Массив, записанный в
    /// самом условии, раскладывается всегда.
    fn condition(&mut self, expr: &Expr) -> Value {
        fn has_list(expr: &Expr) -> bool {
            match expr {
                Expr::Array(_) => true,
                Expr::Paren(own) | Expr::Unary(_, own) | Expr::Percent(own) => has_list(own),
                Expr::Binary(_, left, right) => has_list(left) || has_list(right),
                _ => false,
            }
        }
        if !self.is_ordinary || has_list(expr) {
            let value = self.eval(expr);
            return self.dereference(value);
        }
        let previous = std::mem::replace(&mut self.array_mode, false);
        let value = self.eval(expr);
        let value = self.dereference(value);
        self.array_mode = previous;
        if self.wants_value && !previous {
            self.first_cell(value)
        } else {
            value
        }
    }

    /// Вычисляет выражение, построенное функцией: текст INDIRECT или условие базы.
    pub(crate) fn evaluate_reference(&mut self, expr: &Expr) -> Value {
        self.in_array_mode(|inner| inner.eval(expr))
    }

    fn call(&mut self, name: &str, arguments: &[Expr]) -> Value {
        if let Some(value) = self.special(name, arguments) {
            return value;
        }
        let Some(spec) = functions::find(name) else {
            return self.unsupported(name);
        };
        let outer = self.wants_value;
        let mut values = Vec::with_capacity(arguments.len());
        for (index, argument) in arguments.iter().enumerate() {
            let value = match spec.class(index) {
                Class::Scalar => {
                    self.wants_value = true;
                    let value = self.eval(argument);
                    self.dereference(value)
                }
                Class::Any => {
                    self.wants_value = false;
                    self.eval(argument)
                }
                Class::Array => {
                    self.wants_value = false;
                    self.in_array_mode(|inner| inner.eval(argument))
                }
            };
            values.push(value);
        }
        self.wants_value = outer;
        self.apply(spec, values)
    }

    /// Отмечает, что значение посчитать нельзя. Код ошибки нужен только внутри:
    /// ячейка сохранит прежнее значение из файла и причину.
    pub(crate) fn unsupported(&mut self, name: &str) -> Value {
        self.unsupported.get_or_insert_with(|| name.to_owned());
        Value::Error(ErrorKind::Name)
    }

    /// Вызывает функцию. Скалярные параметры с массивами дают массив результатов.
    pub(super) fn apply(&mut self, spec: &'static functions::Spec, values: Vec<Value>) -> Value {
        if self.pending.is_some() {
            return Value::Blank;
        }
        if !spec.accepts(values.len()) {
            return Value::Error(ErrorKind::Value);
        }
        let keeps = std::mem::replace(&mut self.keeps_rich, spec.keeps_rich);
        let values = match self.seen_rich && !spec.keeps_rich {
            true => values.into_iter().map(without_format).collect(),
            false => values,
        };
        let value = self.lift(spec, values);
        self.keeps_rich = keeps;
        self.seen_rich |= spec.keeps_rich && matches!(value, Value::Rich(_) | Value::Array(_));
        value
    }

    fn lift(&mut self, spec: &'static functions::Spec, values: Vec<Value>) -> Value {
        let mut rows = 1;
        let mut columns = 1;
        let mut lifted = false;
        for (index, value) in values.iter().enumerate() {
            if spec.class(index) == Class::Scalar
                && let Value::Array(array) = value
            {
                lifted = true;
                rows = rows.max(array.rows());
                columns = columns.max(array.columns());
            }
        }
        if !lifted {
            return spec.run(Call::new(self, &values));
        }
        if rows * columns > MAX_ARRAY {
            return Value::Error(ErrorKind::Num);
        }
        let mut output = Vec::with_capacity(rows * columns);
        let mut arguments = values.clone();
        for row in 0..rows {
            for column in 0..columns {
                for (index, value) in values.iter().enumerate() {
                    if spec.class(index) == Class::Scalar
                        && let Value::Array(array) = value
                    {
                        arguments[index] = array
                            .broadcast(row, column)
                            .cloned()
                            .unwrap_or(Value::Error(ErrorKind::Na));
                    }
                }
                let value = spec.run(Call::new(self, &arguments));
                output.push(self.first_cell(value));
            }
        }
        Value::array(Array::new(rows, columns, output))
    }

    /// Одно значение из результата: массив внутри массива Excel не хранит.
    pub(crate) fn first_cell(&mut self, value: Value) -> Value {
        let value = match value {
            Value::Reference(_) => self.in_array_mode(|inner| inner.dereference(value)),
            other => other,
        };
        match value {
            Value::Array(array) => array
                .cells()
                .first()
                .cloned()
                .unwrap_or(Value::Error(ErrorKind::Calc)),
            other => other,
        }
    }

    pub(super) fn builtin(&self, name: &str) -> Option<Value> {
        let canonical = name.to_uppercase();
        catalog::find(&canonical).map(|entry| Value::Lambda(Arc::new(Lambda::Builtin(entry.name))))
    }
}

/// Число без собственного формата и полей. Сущность остаётся собой.
fn without_format(value: Value) -> Value {
    match &value {
        Value::Array(array) => {
            let mut cells = array.cells().iter();
            match cells.any(|cell| matches!(cell, Value::Rich(_))) {
                true => Value::array(array.map(|cell| cell.bare().clone())),
                false => value,
            }
        }
        _ => value.bare().clone(),
    }
}
