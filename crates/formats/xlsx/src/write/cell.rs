//! Запись одной ячейки.

use ro_calc::{Cell, ErrorKind, Value};

use crate::text::{encode, space};

/// Значение, которое хранится в файле. Новые виды ошибок Excel описывает
/// отдельной частью, без неё он принимает только старые коды.
pub(super) fn file_value(value: &Value) -> Value {
    match value {
        Value::Error(
            ErrorKind::Spill
            | ErrorKind::Calc
            | ErrorKind::Connect
            | ErrorKind::Blocked
            | ErrorKind::Unknown
            | ErrorKind::Field,
        ) => Value::Error(ErrorKind::Value),
        Value::Array(array) => array.cells().first().map_or(Value::Blank, file_value),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => value.clone(),
        // Функция или пустая ячейка результата не имеют.
        _ => Value::Blank,
    }
}

pub(super) struct CellXml<'a> {
    pub prefix: &'a str,
    pub cell: Cell,
    pub style: u32,
    /// Незнакомые атрибуты исходной ячейки.
    pub extra: String,
    /// Готовый элемент `f`.
    pub formula: String,
    /// Номер метаданных динамического массива.
    pub metadata: Option<u32>,
    /// Номер значения с полями.
    pub rich: Option<u32>,
    /// Номер общей строки с таким же текстом.
    pub shared: Option<usize>,
    /// Дополнения после значения.
    pub tail: &'a str,
}

impl CellXml<'_> {
    pub fn build(&self, value: &Value) -> String {
        let p = self.prefix;
        let is_formula = !self.formula.is_empty();
        let (kind, body) = match value {
            // Excel предлагает восстановить книгу, если запись результата
            // вроде FACT(170) растянулась на сотни цифр. E без заданной
            // точности сохраняет исходное значение f64 при чтении.
            Value::Number(number) if *number != 0.0 && !(1e-15..1e16).contains(&number.abs()) => {
                ("", format!("<{p}v>{number:E}</{p}v>"))
            }
            Value::Number(number) => ("", format!("<{p}v>{number}</{p}v>")),
            Value::Bool(flag) => ("b", format!("<{p}v>{}</{p}v>", u8::from(*flag))),
            Value::Error(kind) => ("e", format!("<{p}v>{}</{p}v>", kind.code())),
            Value::Text(text) if is_formula => (
                "str",
                format!("<{p}v{}>{}</{p}v>", space(text), encode(text)),
            ),
            Value::Text(text) => match self.shared {
                Some(index) => ("s", format!("<{p}v>{index}</{p}v>")),
                None => (
                    "inlineStr",
                    format!(
                        "<{p}is><{p}t{}>{}</{p}t></{p}is>",
                        space(text),
                        encode(text)
                    ),
                ),
            },
            _ => ("", String::new()),
        };
        let mut output = format!("<{p}c r=\"{}\"", self.cell);
        if self.style != 0 {
            output.push_str(&format!(" s=\"{}\"", self.style));
        }
        if !kind.is_empty() {
            output.push_str(&format!(" t=\"{kind}\""));
        }
        if let Some(metadata) = self.metadata {
            output.push_str(&format!(" cm=\"{metadata}\""));
        }
        if let Some(rich) = self.rich {
            output.push_str(&format!(" vm=\"{rich}\""));
        }
        output.push_str(&self.extra);
        if body.is_empty() && !is_formula && self.tail.is_empty() {
            output.push_str("/>");
        } else {
            output.push_str(&format!(">{}{body}{}</{p}c>", self.formula, self.tail));
        }
        output
    }
}
