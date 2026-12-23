//! Чтение токенов в выражение.

use ro_calc::syntax::{
    ArrayLiteral, BinaryOp, Expr, PrintStyle, StructuredItem, StructuredRef, UnaryOp, print,
};
use ro_calc::{Cell, ErrorKind, Value};
use ro_codecs::bytes::Bytes;

use crate::reference::Frame;
use crate::{Layout, Names, catalog, deep};

/// Формула и книга, в которой она стоит.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub layout: Layout,
    pub names: &'a dyn Names,
    /// Ячейка, к которой относятся смещения.
    pub origin: Cell,
    /// Имя книги. Ссылки с листом в нём записаны смещениями.
    pub is_name: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// Запись формулы для XLSX, без знака равенства.
    Text(String),
    /// Ячейка пользуется формулой другой ячейки: общей или массивом.
    Member(Cell),
    /// Ячейка входит в таблицу «что если».
    DataTable(Cell),
}

impl Source<'_> {
    /// Читает формулу. `None`, если запись повреждена или содержит то, чему нет
    /// соответствия в XLSX.
    pub fn read(&self, tokens: &[u8], extra: &[u8]) -> Option<Body> {
        if let Some(body) = self.owner(tokens, extra) {
            return Some(body);
        }
        deep::run(tokens.len(), || {
            let expr = self.expression(tokens, extra)?;
            Some(Body::Text(print(&expr, PrintStyle::file())))
        })?
    }

    fn owner(&self, tokens: &[u8], extra: &[u8]) -> Option<Body> {
        let mut input = Bytes::new(tokens);
        let token = input.u8()?;
        if !matches!(token, 0x01 | 0x02) {
            return None;
        }
        let cell = match self.layout {
            Layout::Biff8 => Cell::new(u32::from(input.u16()?), u32::from(input.u16()?)),
            Layout::Biff12 => Cell::new(input.u32()?, Bytes::new(extra).u32()?),
        };
        Some(if token == 0x01 {
            Body::Member(cell)
        } else {
            Body::DataTable(cell)
        })
    }

    fn expression(&self, tokens: &[u8], extra: &[u8]) -> Option<Expr> {
        let mut reader = Reader {
            source: self,
            input: Bytes::new(tokens),
            extra: Bytes::new(extra),
            stack: Vec::new(),
        };
        while !reader.input.is_empty() {
            reader.token()?;
        }
        let expr = reader.stack.pop()?;
        reader.stack.is_empty().then_some(expr)
    }
}

struct Reader<'a> {
    source: &'a Source<'a>,
    input: Bytes<'a>,
    /// Данные констант-массивов. Идут в порядке токенов.
    extra: Bytes<'a>,
    stack: Vec<Expr>,
}

impl Reader<'_> {
    fn token(&mut self) -> Option<()> {
        let token = self.input.u8()?;
        // У операндов три записи: ссылка, значение и массив.
        let base = if token >= 0x20 {
            token & 0x1F | 0x20
        } else {
            token
        };
        let expr = match base {
            0x03..=0x11 => return self.binary(operator(base)?),
            0x12 => self.unary(UnaryOp::Plus)?,
            0x13 => self.unary(UnaryOp::Minus)?,
            0x14 => {
                let inner = self.stack.pop()?;
                Expr::Percent(Box::new(grouped(inner, 6)))
            }
            0x15 => Expr::Paren(Box::new(self.stack.pop()?)),
            0x16 => Expr::Missing,
            0x17 => Expr::Text(self.string()?),
            0x18 => self.list()?,
            0x19 => return self.attribute(),
            0x1C => Expr::Error(error_of(self.input.u8()?)?),
            0x1D => Expr::Bool(self.input.u8()? != 0),
            0x1E => Expr::Number(f64::from(self.input.u16()?)),
            0x1F => Expr::Number(finite(self.input.f64()?)?),
            0x20 => self.array()?,
            0x21 => {
                let function = catalog::by_id(self.input.u16()?)?;
                self.call(function.name, function.fixed?)?
            }
            0x22 => {
                let count = usize::from(self.input.u8()?);
                let id = self.input.u16()?;
                self.variable(id, count)?
            }
            0x23 => {
                let index = self.input.u32()?;
                let (sheets, name) = self.source.names.name(index)?;
                Expr::Name { sheets, name }
            }
            0x24 | 0x2C => Expr::Reference(self.frame(base == 0x2C).cell(&mut self.input, None)?),
            0x25 | 0x2D => Expr::Reference(self.frame(base == 0x2D).area(&mut self.input, None)?),
            0x26..=0x28 => {
                self.input.skip(6)?;
                if base == 0x26 {
                    self.skip_areas()?;
                }
                return Some(());
            }
            0x29 => return self.input.skip(2),
            0x2A => self.broken(1)?,
            0x2B => self.broken(2)?,
            0x39 => {
                let link = self.input.u16()?;
                let index = self.input.u32()?;
                let (sheets, name) = self.source.names.outer_name(link, index)?;
                Expr::Name { sheets, name }
            }
            0x3A..=0x3D => self.outside(base)?,
            _ => return None,
        };
        self.stack.push(expr);
        Some(())
    }

    fn frame(&self, is_shifted: bool) -> Frame {
        Frame {
            layout: self.source.layout,
            origin: is_shifted.then_some(self.source.origin),
        }
    }

    fn unary(&mut self, op: UnaryOp) -> Option<Expr> {
        let inner = self.stack.pop()?;
        Some(Expr::Unary(op, Box::new(grouped(inner, 6))))
    }

    fn binary(&mut self, op: BinaryOp) -> Option<()> {
        let right = self.stack.pop()?;
        let left = self.stack.pop()?;
        let own = strength(op);
        self.stack.push(Expr::Binary(
            op,
            Box::new(grouped(left, own)),
            Box::new(grouped(right, own + 1)),
        ));
        Some(())
    }

    fn string(&mut self) -> Option<String> {
        match self.source.layout {
            Layout::Biff12 => {
                let count = self.input.u16()?;
                self.input.utf16(usize::from(count))
            }
            Layout::Biff8 => {
                let count = usize::from(self.input.u8()?);
                short_text(&mut self.input, count)
            }
        }
    }

    /// Служебные токены: пробелы, переходы и сумма.
    fn attribute(&mut self) -> Option<()> {
        let kind = self.input.u8()?;
        let data = self.input.u16()?;
        if kind & 0x04 != 0 {
            // Таблица переходов CHOOSE.
            return self.input.skip((usize::from(data) + 1) * 2);
        }
        if kind & 0x10 != 0 {
            let argument = self.stack.pop()?;
            self.stack
                .push(Expr::Call("SUM".to_owned(), vec![argument]));
        }
        Some(())
    }

    fn arguments(&mut self, count: usize) -> Option<Vec<Expr>> {
        let start = self.stack.len().checked_sub(count)?;
        let mut arguments = self.stack.split_off(start);
        for argument in &mut arguments {
            // Запятая объединения внутри вызова читалась бы как разделитель.
            if matches!(argument, Expr::Binary(BinaryOp::Union, ..)) {
                let inner = std::mem::replace(argument, Expr::Missing);
                *argument = Expr::Paren(Box::new(inner));
            }
        }
        Some(arguments)
    }

    fn call(&mut self, name: &str, count: usize) -> Option<Expr> {
        Some(Expr::Call(name.to_owned(), self.arguments(count)?))
    }

    fn variable(&mut self, id: u16, count: usize) -> Option<Expr> {
        // Команды листов макросов в книге без макросов не встречаются.
        if id & 0x8000 != 0 {
            return None;
        }
        if id != 0xFF {
            return self.call(catalog::by_id(id)?.name, count);
        }
        let mut arguments = self.arguments(count)?;
        if arguments.is_empty() {
            return None;
        }
        // Имя новой или пользовательской функции записано первым параметром.
        let callee = arguments.remove(0);
        matches!(callee, Expr::Name { .. }).then(|| Expr::Invoke(Box::new(callee), arguments))
    }

    fn broken(&mut self, cells: usize) -> Option<Expr> {
        self.input.skip(self.source.layout.cell_size() * cells)?;
        Some(Expr::Error(ErrorKind::Ref))
    }

    fn outside(&mut self, base: u8) -> Option<Expr> {
        let link = self.input.u16()?;
        let sheets = self.source.names.sheets(link)?;
        let frame = self.frame(self.source.is_name);
        let cells = if matches!(base, 0x3A | 0x3C) { 1 } else { 2 };
        if matches!(base, 0x3C | 0x3D) || sheets.is_none() {
            self.input.skip(self.source.layout.cell_size() * cells)?;
            return Some(match sheets {
                Some(sheets) => Expr::BrokenReference(Some(sheets)),
                None => Expr::Error(ErrorKind::Ref),
            });
        }
        Some(Expr::Reference(if cells == 1 {
            frame.cell(&mut self.input, sheets)?
        } else {
            frame.area(&mut self.input, sheets)?
        }))
    }

    fn array(&mut self) -> Option<Expr> {
        self.input.skip(self.source.layout.array_padding())?;
        let (rows, columns) = match self.source.layout {
            Layout::Biff8 => {
                let columns = usize::from(self.extra.u8()?) + 1;
                (usize::from(self.extra.u16()?) + 1, columns)
            }
            Layout::Biff12 => {
                let rows = self.extra.u32()? as usize;
                (rows, self.extra.u32()? as usize)
            }
        };
        let count = rows.checked_mul(columns)?;
        // На каждое значение уходит хотя бы два байта.
        if count == 0 || count > self.extra.len() {
            return None;
        }
        let cells = (0..count).map(|_| self.constant()).collect::<Option<_>>()?;
        Some(Expr::Array(ArrayLiteral {
            rows,
            columns,
            cells,
        }))
    }

    fn constant(&mut self) -> Option<Value> {
        let kind = self.extra.u8()?;
        let extra = &mut self.extra;
        if self.source.layout == Layout::Biff12 {
            return Some(match kind {
                0x00 => Value::Number(finite(extra.f64()?)?),
                0x01 => {
                    let count = extra.u16()?;
                    Value::text(extra.utf16(usize::from(count))?)
                }
                0x02 => Value::Bool(extra.u8()? != 0),
                0x04 => {
                    let code = extra.u8()?;
                    extra.skip(3)?;
                    Value::Error(error_of(code)?)
                }
                _ => return None,
            });
        }
        Some(match kind {
            0x00 => {
                extra.skip(8)?;
                Value::text(String::new())
            }
            0x01 => Value::Number(finite(extra.f64()?)?),
            0x02 => {
                let count = usize::from(extra.u16()?);
                Value::text(short_text(extra, count)?)
            }
            0x04 | 0x10 => {
                let code = extra.u8()?;
                extra.skip(7)?;
                if kind == 0x04 {
                    Value::Bool(code != 0)
                } else {
                    Value::Error(error_of(code)?)
                }
            }
            _ => return None,
        })
    }

    /// Области, которые Excel вычислил заранее. Выражение за ними полное.
    fn skip_areas(&mut self) -> Option<()> {
        let (count, size) = match self.source.layout {
            Layout::Biff8 => (usize::from(self.extra.u16()?), 8),
            Layout::Biff12 => (self.extra.u32()? as usize, 16),
        };
        self.extra.skip(count.checked_mul(size)?)
    }

    /// Ссылка на часть таблицы.
    fn list(&mut self) -> Option<Expr> {
        if self.input.u8()? != 0x19 {
            return None;
        }
        self.input.skip(2)?;
        let flags = self.input.u16()?;
        let id = self.input.u32()?;
        let (first, last) = (self.input.u16()?, self.input.u16()?);
        // Повреждённая ссылка и таблица чужой книги.
        if flags & 0x1000 != 0 {
            return Some(Expr::Error(ErrorKind::Ref));
        }
        if flags & 0x2000 != 0 {
            return None;
        }
        let table = self.source.names.table(id)?;
        let column = |index: u16| table.columns.get(usize::from(index)).cloned();
        let columns = match flags & 0x03 {
            0 => None,
            1 => Some((column(first)?, None)),
            _ => Some((column(first)?, Some(column(last)?))),
        };
        Some(Expr::Structured(StructuredRef {
            table: Some(table.name.clone()),
            items: rows_of((flags >> 2) & 0x1F),
            columns,
        }))
    }
}

fn rows_of(kind: u16) -> Vec<StructuredItem> {
    use StructuredItem::{All, Data, Headers, ThisRow, Totals};
    match kind {
        0x01 => vec![All],
        0x02 => vec![Headers],
        0x06 => vec![Headers, Data],
        0x08 => vec![Totals],
        0x0C => vec![Data, Totals],
        0x10 => vec![ThisRow],
        _ => Vec::new(),
    }
}

/// Текст BIFF8: старшие байты могут быть опущены.
fn short_text(input: &mut Bytes, count: usize) -> Option<String> {
    if input.u8()? & 0x01 != 0 {
        return input.utf16(count);
    }
    Some(input.take(count)?.iter().copied().map(char::from).collect())
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

fn operator(token: u8) -> Option<BinaryOp> {
    Some(match token {
        0x03 => BinaryOp::Add,
        0x04 => BinaryOp::Subtract,
        0x05 => BinaryOp::Multiply,
        0x06 => BinaryOp::Divide,
        0x07 => BinaryOp::Power,
        0x08 => BinaryOp::Concat,
        0x09 => BinaryOp::Less,
        0x0A => BinaryOp::LessEqual,
        0x0B => BinaryOp::Equal,
        0x0C => BinaryOp::GreaterEqual,
        0x0D => BinaryOp::Greater,
        0x0E => BinaryOp::NotEqual,
        0x0F => BinaryOp::Intersection,
        0x10 => BinaryOp::Union,
        0x11 => BinaryOp::Range,
        _ => return None,
    })
}

/// Старшинство знака. Больше — связывает сильнее.
fn strength(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Equal
        | BinaryOp::NotEqual
        | BinaryOp::Less
        | BinaryOp::LessEqual
        | BinaryOp::Greater
        | BinaryOp::GreaterEqual => 1,
        BinaryOp::Concat => 2,
        BinaryOp::Add | BinaryOp::Subtract => 3,
        BinaryOp::Multiply | BinaryOp::Divide => 4,
        BinaryOp::Power => 5,
        BinaryOp::Union => 8,
        BinaryOp::Intersection => 9,
        BinaryOp::Range => 10,
    }
}

/// Скобки, если без них выражение прочиталось бы иначе. Excel записывает их
/// отдельным токеном, другие программы иногда нет.
fn grouped(expr: Expr, least: u8) -> Expr {
    let own = match &expr {
        Expr::Binary(op, ..) => strength(*op),
        Expr::Percent(_) => 6,
        Expr::Unary(..) => 7,
        _ => return expr,
    };
    if own < least {
        Expr::Paren(Box::new(expr))
    } else {
        expr
    }
}

/// Ошибка по номеру в файле.
pub fn error_of(code: u8) -> Option<ErrorKind> {
    Some(match code {
        0x00 => ErrorKind::Null,
        0x07 => ErrorKind::Div0,
        0x0F => ErrorKind::Value,
        0x17 => ErrorKind::Ref,
        0x1D => ErrorKind::Name,
        0x24 => ErrorKind::Num,
        0x2A => ErrorKind::Na,
        0x2B => ErrorKind::GettingData,
        _ => return None,
    })
}

/// Номер ошибки в файле. У новых ошибок своего номера нет, для старых версий
/// Excel заменяет их на `#VALUE!`.
pub fn error_code(kind: ErrorKind) -> u8 {
    match kind {
        ErrorKind::Null => 0x00,
        ErrorKind::Div0 => 0x07,
        ErrorKind::Ref => 0x17,
        ErrorKind::Name => 0x1D,
        ErrorKind::Num => 0x24,
        ErrorKind::Na => 0x2A,
        ErrorKind::GettingData => 0x2B,
        _ => 0x0F,
    }
}
