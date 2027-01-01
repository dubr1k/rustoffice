//! Функции листа. Каждая группа живёт в своём модуле и описывает себя таблицей.
//!
//! Сигнатура — строка из букв параметров:
//! - `s` — скаляр. Если передан массив, функция вызывается для каждого элемента;
//! - `r` — значение как есть: ссылка, массив или скаляр;
//! - `a` — массив. Вложенные выражения вычисляются в режиме массива даже в
//!   старых формулах, как у SUMPRODUCT;
//! - `?` после буквы — параметр необязателен;
//! - `*` и `+` после буквы или группы в скобках — повтор, от нуля или от одного.

mod aggregate;
mod arrays;
mod baht;
mod bonds;
mod complex;
mod criteria;
mod database;
mod date;
mod distributions;
mod engineering;
mod euro;
mod fields;
mod financial;
mod forecast;
mod group;
mod higher;
mod information;
mod logical;
mod lookup;
mod math;
mod pivot;
mod regex;
mod statistics;
mod subtotal;
mod text;
mod units;
mod wildcard;
mod xml;

pub use criteria::{Criterion, Relation};

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::catalog;
use crate::eval::Call;
use crate::value::{ErrorKind, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Scalar,
    Any,
    Array,
}

pub(crate) type Run = fn(&mut Call<'_, '_>) -> Result<Value, ErrorKind>;

/// Строка таблицы функций: имя, сигнатура, реализация.
pub(crate) type Row = (&'static str, &'static str, Run);

pub(crate) struct Spec {
    fixed: Vec<Class>,
    repeated: Vec<Class>,
    minimum: usize,
    run: Run,
    /// Число приходит вместе с собственным форматом и полями.
    pub keeps_rich: bool,
}

impl Spec {
    fn parse(signature: &str, run: Run) -> Self {
        let mut spec = Self {
            fixed: Vec::new(),
            repeated: Vec::new(),
            minimum: 0,
            run,
            keeps_rich: false,
        };
        let mut group: Vec<Class> = Vec::new();
        let mut in_group = false;
        for symbol in signature.chars() {
            match symbol {
                's' | 'r' | 'a' => {
                    let class = match symbol {
                        's' => Class::Scalar,
                        'r' => Class::Any,
                        _ => Class::Array,
                    };
                    if in_group {
                        group.push(class);
                    } else {
                        spec.fixed.push(class);
                        spec.minimum += 1;
                        group = vec![class];
                    }
                }
                '(' => {
                    in_group = true;
                    group.clear();
                }
                ')' => in_group = false,
                '?' => spec.minimum -= 1,
                '*' | '+' => {
                    if spec.fixed.last().is_some()
                        && signature.ends_with(symbol)
                        && !signature.contains('(')
                    {
                        // Повторяется последний одиночный параметр.
                        spec.fixed.pop();
                        spec.minimum -= 1;
                    }
                    if symbol == '+' {
                        spec.minimum += group.len();
                    }
                    spec.repeated = std::mem::take(&mut group);
                }
                _ => unreachable!("неизвестный символ сигнатуры {symbol}"),
            }
        }
        spec
    }

    pub fn class(&self, index: usize) -> Class {
        match self.fixed.get(index) {
            Some(class) => *class,
            None if self.repeated.is_empty() => Class::Any,
            None => self.repeated[(index - self.fixed.len()) % self.repeated.len()],
        }
    }

    pub fn accepts(&self, count: usize) -> bool {
        if count < self.minimum {
            return false;
        }
        match count.checked_sub(self.fixed.len()) {
            None | Some(0) => true,
            Some(_) if self.repeated.is_empty() => false,
            Some(extra) => extra.is_multiple_of(self.repeated.len()),
        }
    }

    pub fn run(&self, mut call: Call<'_, '_>) -> Value {
        (self.run)(&mut call).into()
    }
}

static REGISTRY: LazyLock<HashMap<&'static str, Spec>> = LazyLock::new(|| {
    let tables: &[&[Row]] = &[
        aggregate::TABLE,
        arrays::TABLE,
        bonds::TABLE,
        complex::TABLE,
        criteria::TABLE,
        database::TABLE,
        date::TABLE,
        distributions::TABLE,
        engineering::TABLE,
        euro::TABLE,
        fields::TABLE,
        financial::TABLE,
        forecast::TABLE,
        group::TABLE,
        higher::TABLE,
        information::TABLE,
        logical::TABLE,
        lookup::TABLE,
        math::TABLE,
        pivot::TABLE,
        regex::TABLE,
        statistics::TABLE,
        subtotal::TABLE,
        text::TABLE,
        units::TABLE,
        xml::TABLE,
    ];
    let mut registry = HashMap::new();
    for (name, signature, run) in tables.iter().copied().flatten() {
        let mut spec = Spec::parse(signature, *run);
        spec.keeps_rich = KEEPS_RICH.contains(name);
        let previous = registry.insert(*name, spec);
        debug_assert!(previous.is_none(), "функция {name} описана дважды");
        debug_assert!(
            catalog::find(name).is_some(),
            "функции {name} нет в реестре"
        );
    }
    registry
});

pub(crate) fn find(name: &str) -> Option<&'static Spec> {
    // Доступна только с явно предоставленным ответом. Не включаем её
    // в число функций, вычисляемых при обычном открытии книги.
    static WEB: LazyLock<Spec> = LazyLock::new(|| {
        Spec::parse("s", |call| {
            let url = call.text(0)?;
            Ok(match call.evaluator.book.web_response(&url) {
                Some(text) => Value::Text(text),
                None => call.evaluator.unsupported("WEBSERVICE"),
            })
        })
    });
    match name {
        "WEBSERVICE" => Some(&WEB),
        _ => REGISTRY.get(name),
    }
}

/// Функции, которые передают значения дальше, а не считают по ним. Формат и
/// поля чисел сохраняют только они.
const KEEPS_RICH: &[&str] = &[
    "ENTITY",
    "FIELDVALUE",
    "FORMATNUMBER",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "DROP",
    "EXPAND",
    "FILTER",
    "HLOOKUP",
    "HSTACK",
    "INDEX",
    "LOOKUP",
    "SORT",
    "SORTBY",
    "TAKE",
    "TOCOL",
    "TOROW",
    "TRANSPOSE",
    "UNIQUE",
    "VLOOKUP",
    "VSTACK",
    "WRAPCOLS",
    "WRAPROWS",
    "XLOOKUP",
];

/// Функции, которые вычислитель разбирает сам.
const SPECIAL: &[&str] = &[
    "IF", "IFS", "SWITCH", "CHOOSE", "IFERROR", "IFNA", "LET", "LAMBDA",
];

/// Умеет ли движок вычислять функцию. Имя каноническое, в верхнем регистре.
pub fn is_implemented(name: &str) -> bool {
    SPECIAL.contains(&name) || REGISTRY.contains_key(name)
}

/// Допустимо ли число аргументов. Проверяется при вводе формулы, как в Excel.
pub(crate) fn accepts(name: &str, count: usize) -> bool {
    let special = match name {
        // Даже без сервиса проверяем сигнатуры при вводе. При чтении
        // незнакомых вариантов из файла сохраняется исходное выражение.
        "CALL" | "CUBEVALUE" => 1..=255,
        "REGISTER.ID" => 2..=3,
        "RTD" => 3..=255,
        "CUBEKPIMEMBER" | "CUBERANKEDMEMBER" => 3..=4,
        "CUBEMEMBER" => 2..=3,
        "CUBEMEMBERPROPERTY" => 3..=3,
        "CUBESET" => 2..=5,
        "CUBESETCOUNT" | "DETECTLANGUAGE" => 1..=1,
        "IMAGE" => 1..=5,
        "STOCKHISTORY" => 2..=255,
        "TRANSLATE" => 1..=3,
        "IF" => 2..=3,
        "IFERROR" | "IFNA" => 2..=2,
        "IFS" => return count >= 2 && count.is_multiple_of(2),
        "SWITCH" => 3..=254,
        "CHOOSE" => 2..=255,
        "LET" => return count >= 3 && !count.is_multiple_of(2),
        "LAMBDA" => 1..=254,
        _ => return find(name).is_none_or(|spec| spec.accepts(count)),
    };
    special.contains(&count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_describe_arity() {
        let spec = |signature| Spec::parse(signature, |_| Ok(Value::Blank));
        let round = spec("ss?");
        assert!(!round.accepts(0) && round.accepts(1) && round.accepts(2) && !round.accepts(3));
        let sum = spec("r+");
        assert!(!sum.accepts(0) && sum.accepts(1) && sum.accepts(200));
        let sumifs = spec("r(rs)+");
        assert!(!sumifs.accepts(1) && sumifs.accepts(3) && !sumifs.accepts(4));
        assert_eq!(sumifs.class(4), Class::Scalar);
        assert_eq!(sumifs.class(3), Class::Any);
        let concat = spec("sr*");
        assert!(concat.accepts(1) && concat.accepts(4));
        assert_eq!(concat.class(0), Class::Scalar);
    }
}
