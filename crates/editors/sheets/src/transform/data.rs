//! Сравниваем значения, а не округлённые надписи на экране.

use super::{DataKind, INVALID, Transform, TransformTest};
use crate::{EditError, Workbook};
use ro_calc::{Area, CalculationState, Cell, CellKey, Value, ValueSource, datetime};
use ro_i18n::{Language, tr};
use std::{cmp::Ordering, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Finite(f64);

// Создаётся только из конечного числа. Оба знака нуля дают один ключ.
impl Eq for Finite {}
impl PartialOrd for Finite {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Finite {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.0 + 0.0).total_cmp(&(other.0 + 0.0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Datum {
    Number(Finite),
    Date(Finite),
    Text(Arc<str>),
    Boolean(bool),
    Blank,
}

impl Datum {
    pub(super) fn number(value: f64) -> Self {
        Self::Number(Finite(value))
    }
    pub(super) fn numeric(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(n.0),
            _ => None,
        }
    }
    pub(super) fn value(&self) -> Value {
        match self {
            Self::Number(n) | Self::Date(n) => Value::Number(n.0),
            Self::Text(t) => Value::Text(t.clone()),
            Self::Boolean(flag) => Value::Bool(*flag),
            Self::Blank => Value::Blank,
        }
    }
}

pub(super) struct Test {
    pub column: u32,
    test: TransformTest,
    wanted: Datum,
}

impl Test {
    pub fn accepts(&self, actual: &Datum) -> bool {
        use TransformTest::*;
        if std::mem::discriminant(actual) != std::mem::discriminant(&self.wanted) {
            return self.test == NotEqual;
        }
        match self.test {
            Equal => actual == &self.wanted,
            NotEqual => actual != &self.wanted,
            Greater => actual > &self.wanted,
            Less => actual < &self.wanted,
            AtLeast => actual >= &self.wanted,
            AtMost => actual <= &self.wanted,
            Contains => {
                matches!((actual,&self.wanted),(Datum::Text(s), Datum::Text(part)) if s.contains(part.as_ref()))
            }
        }
    }
}

pub(super) fn compile(plan: &Transform, date_1904: bool) -> Result<Vec<Test>, EditError> {
    plan.filters
        .iter()
        .map(|f| {
            let invalid = || EditError::Rule(INVALID);
            if f.value.len() > 1024
                || (f.test == TransformTest::Contains && f.kind != DataKind::Text)
                || (matches!(f.kind, DataKind::Boolean | DataKind::Blank)
                    && !matches!(f.test, TransformTest::Equal | TransformTest::NotEqual))
            {
                return Err(invalid());
            }
            let wanted = parse(&f.value, f.kind, date_1904)?;
            Ok(Test {
                column: f.column,
                test: f.test,
                wanted,
            })
        })
        .collect()
}

fn parse(input: &str, kind: DataKind, date_1904: bool) -> Result<Datum, EditError> {
    let invalid = || EditError::Rule(INVALID);
    let text = input.trim();
    let wanted = match kind {
        DataKind::Blank if text.is_empty() => Datum::Blank,
        DataKind::Blank => return Err(invalid()),
        DataKind::Text => Datum::Text(input.into()),
        DataKind::Boolean => Datum::Boolean(text.parse().map_err(|_| invalid())?),
        DataKind::Number => {
            let value = text
                .replace(',', ".")
                .parse::<f64>()
                .map_err(|_| invalid())?;
            if !value.is_finite() {
                return Err(invalid());
            }
            Datum::number(value)
        }
        DataKind::Date => {
            if text.len() != 10
                || !text.bytes().enumerate().all(|(i, b)| {
                    if i == 4 || i == 7 {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
            {
                return Err(invalid());
            }
            let day = datetime::parse_date(text, Language::English).ok_or_else(invalid)?;
            let offset = if date_1904 {
                datetime::OFFSET_1904
            } else {
                0.0
            };
            Datum::Date(Finite(day - offset))
        }
    };
    Ok(wanted)
}

impl Datum {
    pub(super) fn convert(self, kind: DataKind, mac: bool) -> Option<Self> {
        use DataKind as K;
        let offset = if mac { datetime::OFFSET_1904 } else { 0.0 };
        match (&self, kind) {
            (Self::Blank, _)
            | (Self::Text(_), K::Text)
            | (Self::Number(_), K::Number)
            | (Self::Date(_), K::Date)
            | (Self::Boolean(_), K::Boolean) => Some(self),
            (Self::Text(text), _) if text.len() <= 1024 => parse(text, kind, mac).ok(),
            (Self::Number(n), K::Date) if datetime::from_serial(n.0 + offset).is_some() => {
                Some(Self::Date(*n))
            }
            (Self::Date(n), K::Number) => Some(Self::Number(*n)),
            (Self::Boolean(b), K::Text) => Some(Self::Text(b.to_string().into())),
            (Self::Number(n), K::Text) => Some(Self::Text(n.0.to_string().into())),
            (Self::Date(n), K::Text) if n.0.fract() == 0.0 => {
                let d = datetime::from_serial(n.0 + offset)?;
                Some(Self::Text(
                    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day).into(),
                ))
            }
            _ => None,
        }
    }
}

pub(super) struct Source<'a> {
    pub model: &'a Workbook,
    pub area: Area,
    pub plan: &'a Transform,
}

impl Source<'_> {
    pub(super) fn key(&self, row: u32, column: u32) -> CellKey {
        let first = self.area.range.start;
        CellKey::new(self.area.sheet, Cell::new(row, first.column + column - 1))
    }

    pub fn bad_cell(&self, row: u32, column: u32) -> EditError {
        let key = self.key(row, column);
        let at = self.model.address(key);
        let value = self.model.book.value(key);
        let error = match value {
            Value::Error(kind) => kind.code(),
            _ => "",
        };
        EditError::Refused(
            tr!(
                self.model.book.environment.language,
                "в {at} неподходящее значение или ошибка расчёта {error}",
                "invalid value or calculation error at {at} {error}"
            )
            .trim_end()
            .to_owned(),
        )
    }

    pub fn read(&self, row: u32, column: u32) -> Result<Datum, EditError> {
        let key = self.key(row, column);
        let view = self.model.book.view(key);
        if view.state != CalculationState::Current || view.source == ValueSource::Cached {
            return Err(self.bad_cell(row, column));
        }
        match view.value {
            Value::Blank => Ok(Datum::Blank),
            Value::Text(s) => Ok(Datum::Text(s)),
            Value::Bool(b) => Ok(Datum::Boolean(b)),
            Value::Number(n) if n.is_finite() => {
                if self.model.format(key).number.is_date() {
                    Ok(Datum::Date(Finite(n)))
                } else {
                    Ok(Datum::number(n))
                }
            }
            _ => Err(self.bad_cell(row, column)),
        }
    }
}
