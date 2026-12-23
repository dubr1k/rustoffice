use std::fmt;
use std::sync::Arc;

use crate::address::Area;
use crate::eval::Lambda;
use crate::rich::Rich;

/// Ошибки Excel. Порядок совпадает с кодами функции ERROR.TYPE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ErrorKind {
    Null,
    Div0,
    Value,
    Ref,
    Name,
    Num,
    Na,
    GettingData,
    Spill,
    Connect,
    Blocked,
    Unknown,
    Field,
    Calc,
}

impl ErrorKind {
    pub const ALL: [ErrorKind; 14] = [
        Self::Null,
        Self::Div0,
        Self::Value,
        Self::Ref,
        Self::Name,
        Self::Num,
        Self::Na,
        Self::GettingData,
        Self::Spill,
        Self::Connect,
        Self::Blocked,
        Self::Unknown,
        Self::Field,
        Self::Calc,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Null => "#NULL!",
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Num => "#NUM!",
            Self::Na => "#N/A",
            Self::GettingData => "#GETTING_DATA",
            Self::Spill => "#SPILL!",
            Self::Connect => "#CONNECT!",
            Self::Blocked => "#BLOCKED!",
            Self::Unknown => "#UNKNOWN!",
            Self::Field => "#FIELD!",
            Self::Calc => "#CALC!",
        }
    }

    /// Номер для функции ERROR.TYPE.
    pub fn number(self) -> u32 {
        Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0) as u32 + 1
    }

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.code().eq_ignore_ascii_case(code))
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Двумерный массив, хранится по строкам.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Array {
    rows: usize,
    columns: usize,
    cells: Vec<Value>,
}

impl Array {
    /// Создаёт массив. Число ячеек обязано совпадать с размерами.
    pub fn new(rows: usize, columns: usize, cells: Vec<Value>) -> Self {
        assert_eq!(
            rows * columns,
            cells.len(),
            "размер массива не совпадает с данными"
        );
        Self {
            rows,
            columns,
            cells,
        }
    }

    pub fn filled(rows: usize, columns: usize, value: Value) -> Self {
        Self::new(rows, columns, vec![value; rows * columns])
    }

    pub fn from_fn(
        rows: usize,
        columns: usize,
        mut make: impl FnMut(usize, usize) -> Value,
    ) -> Self {
        let mut cells = Vec::with_capacity(rows * columns);
        for row in 0..rows {
            for column in 0..columns {
                cells.push(make(row, column));
            }
        }
        Self::new(rows, columns, cells)
    }

    pub fn column(cells: Vec<Value>) -> Self {
        Self::new(cells.len(), 1, cells)
    }

    pub fn row(cells: Vec<Value>) -> Self {
        Self::new(1, cells.len(), cells)
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn get(&self, row: usize, column: usize) -> &Value {
        &self.cells[row * self.columns + column]
    }

    /// Значение с повторением единственной строки или столбца. `None` вне массива.
    pub fn broadcast(&self, row: usize, column: usize) -> Option<&Value> {
        let row = if self.rows == 1 { 0 } else { row };
        let column = if self.columns == 1 { 0 } else { column };
        (row < self.rows && column < self.columns).then(|| self.get(row, column))
    }

    pub fn cells(&self) -> &[Value] {
        &self.cells
    }

    pub fn row_slice(&self, row: usize) -> &[Value] {
        &self.cells[row * self.columns..(row + 1) * self.columns]
    }

    pub fn column_values(&self, column: usize) -> impl Iterator<Item = &Value> {
        (0..self.rows).map(move |row| self.get(row, column))
    }

    pub fn transposed(&self) -> Self {
        Self::from_fn(self.columns, self.rows, |row, column| {
            self.get(column, row).clone()
        })
    }

    pub fn map(&self, change: impl FnMut(&Value) -> Value) -> Self {
        Self::new(
            self.rows,
            self.columns,
            self.cells.iter().map(change).collect(),
        )
    }
}

/// Значение внутри вычисления.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Value {
    /// Пустая ячейка. Ведёт себя как 0, "" или FALSE в зависимости от места.
    #[default]
    Blank,
    Number(f64),
    Text(Arc<str>),
    Bool(bool),
    Error(ErrorKind),
    Array(Arc<Array>),
    /// Ссылка на одну или несколько областей. Не может быть итогом ячейки.
    #[serde(skip)]
    Reference(Arc<[Area]>),
    /// Функция тоже не бывает итогом ячейки.
    #[serde(skip)]
    Lambda(Arc<Lambda>),
    /// Значение с полями или своим форматом. В ячейке хранится обычное значение,
    /// а остальное лежит рядом с ним.
    Rich(Arc<Rich>),
    /// Пропущенный аргумент: `IF(a,,b)`.
    Missing,
}

impl Value {
    pub fn text(text: impl AsRef<str>) -> Self {
        Self::Text(Arc::from(text.as_ref()))
    }

    pub fn array(array: Array) -> Self {
        Self::Array(Arc::new(array))
    }

    pub fn area(area: Area) -> Self {
        Self::Reference(Arc::from([area]))
    }

    /// Число или #NUM!, если результат не конечен.
    pub fn number(number: f64) -> Self {
        if number.is_finite() {
            // Отрицательный ноль в Excel не встречается.
            Self::Number(if number == 0.0 { 0.0 } else { number })
        } else {
            Self::Error(ErrorKind::Num)
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank | Self::Missing)
    }

    /// Имя типа для внешних интерфейсов.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Blank | Self::Missing => "empty",
            Self::Number(_) => "number",
            Self::Text(_) => "text",
            Self::Bool(_) => "boolean",
            Self::Error(_) => "error",
            Self::Array(_) => "array",
            Self::Reference(_) => "reference",
            Self::Lambda(_) => "lambda",
            Self::Rich(rich) => rich.plain().type_name(),
        }
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Self::number(number)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(Arc::from(text))
    }
}

impl From<ErrorKind> for Value {
    fn from(kind: ErrorKind) -> Self {
        Self::Error(kind)
    }
}

impl From<Result<Value, ErrorKind>> for Value {
    fn from(result: Result<Value, ErrorKind>) -> Self {
        result.unwrap_or_else(Self::Error)
    }
}

/// Текст числа в общем формате: до 15 значащих цифр, экспонента по правилам Excel.
pub fn general_text(number: f64) -> String {
    if number == 0.0 {
        return "0".into();
    }
    let scientific = format!("{:.14e}", number.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let sign = if number < 0.0 { "-" } else { "" };
    let count = digits.len() as i32;
    if (-5..0).contains(&exponent) && count - exponent <= 20 {
        let zeros = "0".repeat((-exponent - 1) as usize);
        return format!("{sign}0.{zeros}{digits}");
    }
    if (0..21).contains(&exponent) {
        if count <= exponent + 1 {
            let zeros = "0".repeat((exponent + 1 - count) as usize);
            return format!("{sign}{digits}{zeros}");
        }
        let (whole, fraction) = digits.split_at(exponent as usize + 1);
        return format!("{sign}{whole}.{fraction}");
    }
    let (first, rest) = digits.split_at(1);
    let point = if rest.is_empty() { "" } else { "." };
    let exponent_sign = if exponent < 0 { '-' } else { '+' };
    format!(
        "{sign}{first}{point}{rest}E{exponent_sign}{:02}",
        exponent.abs()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn general_text_follows_excel() {
        for (number, text) in [
            (0.0, "0"),
            (-0.5, "-0.5"),
            (37.5, "37.5"),
            (1.0 / 3.0, "0.333333333333333"),
            (0.1 + 0.2, "0.3"),
            (1e15, "1000000000000000"),
            (1.5e21, "1.5E+21"),
            (1e-5, "0.00001"),
            (1.23e-10, "1.23E-10"),
            (123456789012345680.0, "123456789012346000"),
        ] {
            assert_eq!(general_text(number), text);
        }
    }

    #[test]
    fn error_codes_round_trip() {
        for kind in ErrorKind::ALL {
            assert_eq!(ErrorKind::parse(kind.code()), Some(kind));
        }
        assert_eq!(ErrorKind::Na.number(), 7);
        assert_eq!(ErrorKind::Calc.number(), 14);
    }
}
