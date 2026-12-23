use std::fmt::Write;

use ro_i18n::Language;

use super::ast::{Axis, BinaryOp, Corner, Expr, SheetSpec, StructuredItem, StructuredRef, UnaryOp};
use super::field;
use super::locale::{FormulaLocale, RefStyle};
use crate::address::{Cell, column_name, parse_column};
use crate::catalog;
use crate::value::{Value, general_text};

#[derive(Debug, Clone, Copy)]
pub struct PrintStyle {
    pub locale: Language,
    pub references: RefStyle,
    /// Ячейка с формулой, нужна для относительных адресов R1C1.
    pub origin: Cell,
    /// Вид для файла: служебные префиксы новых функций и параметров LAMBDA.
    pub for_file: bool,
}

impl PrintStyle {
    /// Вид для строки формул.
    pub fn display(locale: Language) -> Self {
        Self {
            locale,
            references: RefStyle::A1,
            origin: Cell::default(),
            for_file: false,
        }
    }

    pub fn file() -> Self {
        Self {
            for_file: true,
            ..Self::display(Language::English)
        }
    }
}

/// Печатает выражение без начального знака равенства.
pub fn print(expr: &Expr, style: PrintStyle) -> String {
    let mut printer = Printer {
        output: String::new(),
        style,
        parameters: Vec::new(),
    };
    printer.expr(expr);
    printer.output
}

struct Printer {
    output: String,
    style: PrintStyle,
    /// Имена параметров LET и LAMBDA, видимые в текущем месте.
    parameters: Vec<String>,
}

impl Printer {
    fn expr(&mut self, expr: &Expr) {
        let locale = self.style.locale;
        match expr {
            Expr::Number(number) => self.number(*number),
            Expr::Text(text) => {
                let _ = write!(self.output, "\"{}\"", text.replace('"', "\"\""));
            }
            Expr::Bool(value) => self.output.push_str(locale.boolean(*value)),
            Expr::Error(kind) => self.output.push_str(locale.error(*kind)),
            Expr::Missing => {}
            Expr::Array(array) => {
                self.output.push('{');
                for (index, cell) in array.cells.iter().enumerate() {
                    if index > 0 {
                        let separator = if index % array.columns == 0 {
                            locale.array_row()
                        } else {
                            locale.array_column()
                        };
                        self.output.push(separator);
                    }
                    self.constant(cell);
                }
                self.output.push('}');
            }
            Expr::Reference(reference) => {
                self.sheets(reference.sheets.as_ref());
                self.corner(&reference.start);
                if let Some(end) = &reference.end {
                    self.output.push(':');
                    self.corner(end);
                }
            }
            Expr::Unparsed(text) => self.output.push_str(text),
            Expr::BrokenReference(sheets) => {
                self.sheets(sheets.as_ref());
                self.output.push_str(locale.error(crate::ErrorKind::Ref));
            }
            Expr::Name { sheets, name } => {
                self.sheets(sheets.as_ref());
                self.name(name);
            }
            Expr::Function(name) => {
                if self.style.for_file {
                    self.output.push_str("_xleta.");
                    self.output.push_str(name);
                } else {
                    self.output.push_str(&locale.function(name));
                }
            }
            Expr::Structured(reference) => self.structured(reference),
            Expr::Unary(op, inner) => {
                self.output.push(match op {
                    UnaryOp::Plus => '+',
                    UnaryOp::Minus => '-',
                });
                self.expr(inner);
            }
            Expr::Percent(inner) => {
                self.expr(inner);
                self.output.push('%');
            }
            Expr::Binary(op, left, right) => {
                self.expr(left);
                self.output.push_str(match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Subtract => "-",
                    BinaryOp::Multiply => "*",
                    BinaryOp::Divide => "/",
                    BinaryOp::Power => "^",
                    BinaryOp::Concat => "&",
                    BinaryOp::Equal => "=",
                    BinaryOp::NotEqual => "<>",
                    BinaryOp::Less => "<",
                    BinaryOp::LessEqual => "<=",
                    BinaryOp::Greater => ">",
                    BinaryOp::GreaterEqual => ">=",
                    BinaryOp::Range => ":",
                    BinaryOp::Intersection => " ",
                    BinaryOp::Union => return self.union(right),
                });
                self.expr(right);
            }
            Expr::Call(name, arguments) => match field::split(expr) {
                Some((value, field)) if self.is_dotted(value) => self.field(value, field),
                _ => self.call(name, arguments),
            },
            Expr::Invoke(callee, arguments) => {
                self.expr(callee);
                self.arguments(arguments, false);
            }
            Expr::Paren(inner) => {
                self.output.push('(');
                self.expr(inner);
                self.output.push(')');
            }
            Expr::Implicit(inner) => {
                if self.style.for_file {
                    // В файле `@` записывается функцией SINGLE.
                    self.output.push_str("_xlfn.SINGLE(");
                    self.expr(inner);
                    self.output.push(')');
                } else {
                    self.output.push('@');
                    self.expr(inner);
                }
            }
            Expr::Spill(inner) => {
                if self.style.for_file {
                    self.output.push_str("_xlfn.ANCHORARRAY(");
                    self.expr(inner);
                    self.output.push(')');
                } else {
                    self.expr(inner);
                    self.output.push('#');
                }
            }
        }
    }

    /// Показывать ли поле через точку. В файл идёт вызов FIELDVALUE.
    fn is_dotted(&self, value: &Expr) -> bool {
        if self.style.for_file || self.style.references != RefStyle::A1 {
            return false;
        }
        match value {
            Expr::Reference(reference) => {
                let ends = [Some(&reference.start), reference.end.as_ref()];
                let mut ends = ends.into_iter().flatten();
                ends.all(|corner| corner.row.is_some() && corner.column.is_some())
            }
            Expr::Spill(_) | Expr::Structured(_) => true,
            Expr::Name { sheets: None, name } => {
                let mut known = self.parameters.iter();
                known.any(|known| known.eq_ignore_ascii_case(name))
            }
            _ => field::split(value).is_some_and(|(inner, _)| self.is_dotted(inner)),
        }
    }

    fn field(&mut self, value: &Expr, name: &str) {
        self.expr(value);
        self.output.push('.');
        if field::is_simple(name) {
            self.output.push_str(name);
        } else {
            let _ = write!(self.output, "[{}]", escape(name));
        }
    }

    fn union(&mut self, right: &Expr) {
        self.output.push(self.style.locale.list());
        self.expr(right);
    }

    fn number(&mut self, number: f64) {
        // Кратчайшая запись, из которой читается то же самое число.
        let mut text = general_text(number);
        if text.parse::<f64>().ok() != Some(number) {
            text = format!("{number:?}").replace('e', "E");
            text = text.strip_suffix(".0").map(str::to_owned).unwrap_or(text);
        }
        let decimal = self.style.locale.decimal();
        self.output
            .extend(text.chars().map(|c| if c == '.' { decimal } else { c }));
    }

    fn constant(&mut self, value: &Value) {
        let locale = self.style.locale;
        match value {
            Value::Number(number) => self.number(*number),
            Value::Text(text) => {
                let _ = write!(self.output, "\"{}\"", text.replace('"', "\"\""));
            }
            Value::Bool(value) => self.output.push_str(locale.boolean(*value)),
            Value::Error(kind) => self.output.push_str(locale.error(*kind)),
            _ => self.output.push('0'),
        }
    }

    fn sheets(&mut self, sheets: Option<&SheetSpec>) {
        let Some(spec) = sheets else { return };
        let mut name = String::new();
        if let Some(book) = &spec.book {
            match book.rfind(['\\', '/']) {
                Some(at) => {
                    let _ = write!(name, "{}[{}]", &book[..=at], &book[at + 1..]);
                }
                None => {
                    let _ = write!(name, "[{book}]");
                }
            }
        }
        name.push_str(&spec.first);
        if let Some(last) = &spec.last {
            name.push(':');
            name.push_str(last);
        }
        let plain = [Some(&spec.first), spec.last.as_ref()]
            .into_iter()
            .flatten()
            .all(|part| part.is_empty() || !needs_quotes(part));
        let book_is_plain = spec
            .book
            .as_ref()
            .is_none_or(|book| book.chars().all(|c| c.is_ascii_digit()));
        if plain && book_is_plain {
            self.output.push_str(&name);
        } else {
            let _ = write!(self.output, "'{}'", name.replace('\'', "''"));
        }
        self.output.push('!');
    }

    fn corner(&mut self, corner: &Corner) {
        match self.style.references {
            RefStyle::A1 => {
                let mut axis = |axis: Option<Axis>, text: &dyn Fn(u32) -> String| {
                    if let Some(axis) = axis {
                        if axis.absolute {
                            self.output.push('$');
                        }
                        self.output.push_str(&text(axis.index));
                    }
                };
                axis(corner.column, &column_name);
                axis(corner.row, &|row| (row + 1).to_string());
            }
            RefStyle::R1C1 => {
                let origin = self.style.origin;
                for (letter, axis, base) in [
                    ('R', corner.row, origin.row),
                    ('C', corner.column, origin.column),
                ] {
                    let Some(axis) = axis else { continue };
                    self.output.push(letter);
                    let shift = i64::from(axis.index) - i64::from(base);
                    if axis.absolute {
                        let _ = write!(self.output, "{}", axis.index + 1);
                    } else if shift != 0 {
                        let _ = write!(self.output, "[{shift}]");
                    }
                }
            }
        }
    }

    fn name(&mut self, name: &str) {
        let is_parameter = self
            .parameters
            .iter()
            .any(|known| known.eq_ignore_ascii_case(name));
        if self.style.for_file && is_parameter {
            self.output.push_str("_xlpm.");
        }
        self.output.push_str(name);
    }

    fn call(&mut self, name: &str, arguments: &[Expr]) {
        if self.style.for_file {
            let stored = catalog::find(name).map_or(name, |entry| entry.file_name);
            self.output.push_str(stored);
        } else {
            self.output.push_str(&self.style.locale.function(name));
        }
        let visible = self.parameters.len();
        let names: &mut dyn Iterator<Item = &Expr> = match name {
            "LET" => &mut arguments[..arguments.len().saturating_sub(1)]
                .iter()
                .step_by(2),
            "LAMBDA" => &mut arguments[..arguments.len().saturating_sub(1)].iter(),
            _ => &mut std::iter::empty(),
        };
        for argument in names {
            let argument = match argument {
                // Необязательный параметр записан в скобках: LAMBDA(x,[y],…).
                Expr::Structured(StructuredRef {
                    table: None,
                    columns: Some((name, None)),
                    ..
                }) => name.clone(),
                Expr::Name { name, .. } => name.clone(),
                _ => continue,
            };
            self.parameters.push(argument);
        }
        self.arguments(arguments, name == "LAMBDA");
        self.parameters.truncate(visible);
    }

    fn arguments(&mut self, arguments: &[Expr], lambda: bool) {
        self.output.push('(');
        for (index, argument) in arguments.iter().enumerate() {
            if index > 0 {
                self.output.push(self.style.locale.list());
            }
            if self.style.for_file
                && lambda
                && index + 1 < arguments.len()
                && let Expr::Structured(StructuredRef {
                    table: None,
                    items,
                    columns: Some((name, None)),
                }) = argument
                && items.is_empty()
            {
                // Только объявление [b]. В теле ссылка на b получит _xlpm.
                self.output.push_str("_xlop.");
                self.output.push_str(name);
            } else {
                self.expr(argument);
            }
        }
        self.output.push(')');
    }

    fn structured(&mut self, reference: &StructuredRef) {
        if let Some(table) = &reference.table {
            self.output.push_str(table);
        }
        let locale = self.style.locale;
        let item = |item: StructuredItem| locale.table_item(item);
        match (&reference.items[..], &reference.columns) {
            ([], None) => self.output.push_str("[]"),
            ([], Some((name, None))) => {
                let _ = write!(self.output, "[{}]", escape(name));
            }
            ([only], None) => {
                let _ = write!(self.output, "[{}]", item(*only));
            }
            (items, columns) => {
                self.output.push('[');
                let mut parts: Vec<String> =
                    items.iter().map(|i| format!("[{}]", item(*i))).collect();
                if let Some((first, last)) = columns {
                    let mut part = format!("[{}]", escape(first));
                    if let Some(last) = last {
                        let _ = write!(part, ":[{}]", escape(last));
                    }
                    parts.push(part);
                }
                self.output.push_str(&parts.join(","));
                self.output.push(']');
            }
        }
    }
}

/// Знаки, которые внутри квадратных скобок имеют собственный смысл.
fn escape(name: &str) -> String {
    let mut output = String::new();
    for symbol in name.chars() {
        if matches!(symbol, '[' | ']' | '#' | '\'' | '@') {
            output.push('\'');
        }
        output.push(symbol);
    }
    output
}

fn needs_quotes(name: &str) -> bool {
    let simple = name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'));
    let starts_badly = name
        .chars()
        .next()
        .is_none_or(|c| c.is_ascii_digit() || c == '.');
    // Имя, похожее на адрес, без кавычек читалось бы как ячейка.
    let letters = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let like_a1 = letters.len() < name.len() && parse_column(letters).is_some();
    let upper = name.to_ascii_uppercase();
    let like_r1c1 = upper
        .strip_prefix('R')
        .or_else(|| upper.strip_prefix('C'))
        .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == 'C'));
    !simple || starts_badly || like_a1 || like_r1c1
}

/// Имя листа с кавычками, если они нужны.
pub fn quote_sheet(name: &str) -> String {
    if needs_quotes(name) {
        format!("'{}'", name.replace('\'', "''"))
    } else {
        name.to_owned()
    }
}
