use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

use crate::eval::{Env, Eval};
use crate::fault::Fault;
use crate::kind::Kind;
use crate::syntax::Lambda;
use crate::table::{Names, Table};

/// Значение поля, элемента или ячейки. Ошибка появится при обращении.
pub type Cell = Result<Value, Fault>;

#[derive(Debug, Clone)]
pub struct Record {
    pub names: Arc<Names>,
    pub cells: Arc<[Cell]>,
}

impl Record {
    pub fn new(fields: Vec<(Arc<str>, Cell)>) -> Result<Self, Fault> {
        let (names, cells): (Vec<_>, Vec<_>) = fields.into_iter().unzip();
        Ok(Self {
            names: Names::new(names)?,
            cells: cells.into(),
        })
    }

    pub fn get(&self, name: &str) -> Option<&Cell> {
        self.names.position(name).map(|at| &self.cells[at])
    }

    pub fn fields(&self) -> impl Iterator<Item = (&Arc<str>, &Cell)> {
        self.names.list().iter().zip(self.cells.iter())
    }
}

pub(crate) type Native = fn(&mut Eval<'_>, &[Value]) -> Cell;
pub(crate) type Bound = dyn Fn(&mut Eval<'_>, &[Value]) -> Cell + Send + Sync;

#[derive(Clone)]
pub enum Function {
    #[doc(hidden)]
    Closure(Arc<Lambda>, Env),
    #[doc(hidden)]
    Native(NativeFunction),
    #[doc(hidden)]
    Bound(usize, usize, Arc<Bound>),
    /// Формат двоичных данных.
    #[doc(hidden)]
    Format(Arc<Bound>),
}

#[derive(Clone, Copy)]
pub struct NativeFunction {
    pub(crate) name: &'static str,
    pub(crate) least: usize,
    pub(crate) most: usize,
    pub(crate) call: Native,
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closure(lambda, _) => write!(f, "function/{}", lambda.parameters.len()),
            Self::Native(native) => f.write_str(native.name),
            Self::Bound(least, ..) => write!(f, "function/{least}"),
            Self::Format(_) => f.write_str("function/1"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    Null,
    Logical(bool),
    Number(f64),
    Text(Arc<str>),
    /// Дни от 1 января 1 года.
    Date(i32),
    /// Доли по 100 нс от полуночи.
    Time(i64),
    DateTime(i64),
    /// Местные доли и смещение от UTC в минутах.
    DateTimeZone(i64, i32),
    Duration(i64),
    Binary(Arc<[u8]>),
    List(Arc<[Cell]>),
    Record(Record),
    Table(Table),
    Function(Function),
    Type(Kind),
}

impl Value {
    pub fn text(text: impl AsRef<str>) -> Self {
        Self::Text(text.as_ref().into())
    }

    pub fn list(items: impl IntoIterator<Item = Value>) -> Self {
        Self::List(items.into_iter().map(Ok).collect())
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Logical(_) => "logical",
            Self::Number(_) => "number",
            Self::Text(_) => "text",
            Self::Date(_) => "date",
            Self::Time(_) => "time",
            Self::DateTime(_) => "datetime",
            Self::DateTimeZone(..) => "datetimezone",
            Self::Duration(_) => "duration",
            Self::Binary(_) => "binary",
            Self::List(_) => "list",
            Self::Record(_) => "record",
            Self::Table(_) => "table",
            Self::Function(_) => "function",
            Self::Type(_) => "type",
        }
    }

    /// Момент в UTC для сравнения значений с разным смещением.
    fn utc(ticks: i64, offset: i32) -> i64 {
        ticks - i64::from(offset) * crate::moment::TICKS_PER_MINUTE
    }

    pub fn equals(&self, other: &Self) -> Result<bool, Fault> {
        Ok(match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Logical(a), Self::Logical(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Date(a), Self::Date(b)) => a == b,
            (Self::Time(a), Self::Time(b))
            | (Self::DateTime(a), Self::DateTime(b))
            | (Self::Duration(a), Self::Duration(b)) => a == b,
            (Self::DateTimeZone(a, x), Self::DateTimeZone(b, y)) => {
                Self::utc(*a, *x) == Self::utc(*b, *y)
            }
            (Self::Binary(a), Self::Binary(b)) => a == b,
            (Self::List(a), Self::List(b)) => same_cells(a, b)?,
            (Self::Record(a), Self::Record(b)) => {
                if a.names.len() != b.names.len() {
                    return Ok(false);
                }
                for (name, cell) in a.fields() {
                    let Some(other) = b.get(name) else {
                        return Ok(false);
                    };
                    if !cell.clone()?.equals(&other.clone()?)? {
                        return Ok(false);
                    }
                }
                true
            }
            (Self::Table(a), Self::Table(b)) => {
                if a.width() != b.width() || a.rows.len() != b.rows.len() {
                    return Ok(false);
                }
                for (left, right) in a.rows.iter().zip(b.rows.iter()) {
                    if !a.record(left).equals(&b.record(right))? {
                        return Ok(false);
                    }
                }
                true
            }
            (Self::Type(a), Self::Type(b)) => a == b,
            (Self::Function(Function::Native(a)), Self::Function(Function::Native(b))) => {
                a.name == b.name
            }
            _ => false,
        })
    }

    /// Порядок для сортировки и сравнений. `null` меньше всего остального.
    pub fn compare(&self, other: &Self) -> Result<Ordering, Fault> {
        Ok(match (self, other) {
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Null, _) => Ordering::Less,
            (_, Self::Null) => Ordering::Greater,
            (Self::Logical(a), Self::Logical(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.partial_cmp(b).unwrap_or_else(|| {
                // NaN ставим перед числами, чтобы сортировка была полной.
                b.is_nan().cmp(&a.is_nan())
            }),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Date(a), Self::Date(b)) => a.cmp(b),
            (Self::Time(a), Self::Time(b))
            | (Self::DateTime(a), Self::DateTime(b))
            | (Self::Duration(a), Self::Duration(b)) => a.cmp(b),
            (Self::DateTimeZone(a, x), Self::DateTimeZone(b, y)) => {
                Self::utc(*a, *x).cmp(&Self::utc(*b, *y))
            }
            (Self::Binary(a), Self::Binary(b)) => a.cmp(b),
            _ => {
                return Err(Fault::expression(
                    format!(
                        "нельзя сравнить типы {} и {}",
                        self.type_name(),
                        other.type_name()
                    ),
                    format!(
                        "we cannot compare types {} and {}",
                        self.type_name(),
                        other.type_name()
                    ),
                ));
            }
        })
    }

    /// Порядок сортировки. В отличие от знаков сравнения она принимает значения
    /// разных типов: сначала время и даты, затем числа, логические и текст.
    /// Списки, записи и таблицы порядка не имеют.
    pub fn order(&self, other: &Self) -> Result<Ordering, Fault> {
        let place = |value: &Self| {
            Some(match value {
                Self::Time(_) => 1,
                Self::Date(_) => 2,
                Self::DateTime(_) => 3,
                Self::DateTimeZone(..) => 4,
                Self::Duration(_) => 5,
                Self::Number(_) => 6,
                Self::Logical(_) => 7,
                Self::Text(_) => 8,
                Self::Binary(_) => 9,
                _ => return None,
            })
        };
        match (place(self), place(other)) {
            (Some(a), Some(b)) if a != b => Ok(a.cmp(&b)),
            _ => self.compare(other),
        }
    }

    /// Записывает ключ для группировки: равным значениям соответствуют равные
    /// байты.
    pub(crate) fn write_key(&self, output: &mut Vec<u8>) -> Result<(), Fault> {
        let mut long = |tag: u8, bytes: &[u8]| {
            output.push(tag);
            output.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            output.extend_from_slice(bytes);
        };
        match self {
            Self::Null => output.push(0),
            Self::Logical(value) => output.extend([1, u8::from(*value)]),
            Self::Number(value) => {
                // Ноль со знаком равен обычному нулю.
                let value = if *value == 0.0 { 0.0 } else { *value };
                output.push(2);
                output.extend(value.to_bits().to_le_bytes());
            }
            Self::Text(text) => long(3, text.as_bytes()),
            Self::Date(day) => {
                output.push(4);
                output.extend(day.to_le_bytes());
            }
            Self::Time(ticks) => {
                output.push(5);
                output.extend(ticks.to_le_bytes());
            }
            Self::DateTime(ticks) => {
                output.push(6);
                output.extend(ticks.to_le_bytes());
            }
            Self::DateTimeZone(ticks, offset) => {
                output.push(7);
                output.extend(Self::utc(*ticks, *offset).to_le_bytes());
            }
            Self::Duration(ticks) => {
                output.push(8);
                output.extend(ticks.to_le_bytes());
            }
            Self::Binary(bytes) => long(9, bytes),
            Self::List(items) => {
                output.push(10);
                output.extend((items.len() as u64).to_le_bytes());
                for item in items.iter() {
                    item.clone()?.write_key(output)?;
                }
            }
            Self::Record(record) => {
                let mut fields: Vec<_> = record.fields().collect();
                fields.sort_by_key(|(name, _)| (*name).clone());
                output.push(11);
                output.extend((fields.len() as u64).to_le_bytes());
                for (name, cell) in fields {
                    Self::Text(name.clone()).write_key(output)?;
                    cell.clone()?.write_key(output)?;
                }
            }
            Self::Table(table) => {
                output.push(12);
                output.extend((table.rows.len() as u64).to_le_bytes());
                for row in table.rows.iter() {
                    table.record(row).write_key(output)?;
                }
            }
            Self::Function(_) | Self::Type(_) => long(13, format!("{self:?}").as_bytes()),
        }
        Ok(())
    }
}

fn same_cells(a: &[Cell], b: &[Cell]) -> Result<bool, Fault> {
    if a.len() != b.len() {
        return Ok(false);
    }
    for (left, right) in a.iter().zip(b) {
        if !left.clone()?.equals(&right.clone()?)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Ключ строки или набора значений.
pub(crate) fn key_of<'a>(cells: impl IntoIterator<Item = &'a Cell>) -> Result<Vec<u8>, Fault> {
    let mut output = Vec::new();
    for cell in cells {
        cell.clone()?.write_key(&mut output)?;
    }
    Ok(output)
}
