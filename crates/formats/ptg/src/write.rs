//! Запись выражения токенами.

use ro_calc::syntax::{
    ArrayLiteral, BinaryOp, Expr, RangeRef, RefStyle, SheetSpec, StructuredItem, StructuredRef,
    UnaryOp, parse,
};
use ro_calc::{Cell, ErrorKind, Value};
use ro_codecs::bytes::Put;
use ro_i18n::Language;

use crate::catalog::{self, Function};
use crate::class::{Class, Want};
use crate::read::error_code;
use crate::reference::Frame;
use crate::{Layout, NameLink, Registry, deep};

/// Где стоит формула. От этого зависит вид операндов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Обычная формула ячейки.
    Cell,
    /// Формула массива, в том числе динамического.
    Array,
    /// Имя книги.
    Name,
    /// Условное форматирование или проверка данных.
    Rule,
    /// Перечень допустимых значений: область или имя целиком.
    List,
}

/// Место, куда записывается формула.
pub struct Target<'a> {
    pub layout: Layout,
    pub registry: &'a mut dyn Registry,
    pub kind: Kind,
    /// Ячейка, от которой отсчитываются смещения.
    pub origin: Cell,
}

/// Токены и данные констант-массивов.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Encoded {
    pub tokens: Vec<u8>,
    pub extra: Vec<u8>,
}

impl Target<'_> {
    /// Записывает формулу в виде, в каком она лежит в XLSX. `None`, если в
    /// двоичной записи ей нет соответствия.
    pub fn write(&mut self, text: &str) -> Option<Encoded> {
        deep::run(text.len(), || {
            let expr = parse(text, Language::English, RefStyle::A1, self.origin).ok()?;
            let mut writer = Writer {
                target: self,
                output: Encoded::default(),
                parameters: Vec::new(),
            };
            if has_volatile(&expr) {
                writer.output.tokens.put(&[0x19, 0x01, 0, 0]);
            }
            let kind = writer.target.kind;
            writer.expr(
                &expr,
                Want {
                    reference: matches!(kind, Kind::Name | Kind::List),
                    value: if kind == Kind::Cell {
                        Class::Value
                    } else {
                        Class::Array
                    },
                },
            )?;
            let output = writer.output;
            (output.tokens.len() <= self.layout.max_tokens()).then_some(output)
        })?
    }
}

fn has_volatile(expr: &Expr) -> bool {
    let mut found = false;
    expr.visit(&mut |node| {
        if let Expr::Call(name, _) = node {
            found |= ro_calc::catalog::find(name).is_some_and(|entry| entry.volatile);
        }
    });
    found
}

struct Writer<'a, 'b> {
    target: &'a mut Target<'b>,
    output: Encoded,
    /// Имена параметров LET и LAMBDA, видимые в текущем месте.
    parameters: Vec<String>,
}

impl Writer<'_, '_> {
    fn put(&mut self, token: u8) {
        self.output.tokens.push(token);
    }

    fn expr(&mut self, expr: &Expr, want: Want) -> Option<()> {
        match expr {
            Expr::Number(number) => self.number(*number),
            Expr::Text(text) => self.text(text)?,
            Expr::Bool(value) => self.output.tokens.put(&[0x1D, u8::from(*value)]),
            Expr::Error(kind) => self.output.tokens.put(&[0x1C, code_of(*kind)?]),
            Expr::Missing => self.put(0x16),
            Expr::Array(array) => self.array(array, want)?,
            Expr::Reference(reference) => self.reference(reference, want)?,
            Expr::BrokenReference(sheets) => self.broken(sheets.as_ref(), want)?,
            Expr::Name { sheets, name } => self.name(sheets.as_ref(), name, want.of_reference())?,
            Expr::Function(name) => self.function_name(&format!("_xleta.{name}"))?,
            Expr::Structured(reference) => self.structured(reference, want)?,
            Expr::Unary(op, inner) => {
                self.expr(inner, want.operand())?;
                self.put(match op {
                    UnaryOp::Plus => 0x12,
                    UnaryOp::Minus => 0x13,
                });
            }
            Expr::Percent(inner) => {
                self.expr(inner, want.operand())?;
                self.put(0x14);
            }
            Expr::Binary(op, left, right) => self.binary(*op, left, right, want)?,
            Expr::Call(name, arguments) => self.call(name, arguments, want)?,
            Expr::Invoke(callee, arguments) => {
                let Expr::Name { sheets, name } = callee.as_ref() else {
                    return None;
                };
                if sheets.is_some() || self.is_parameter(name) {
                    self.name(sheets.as_ref(), name, Class::Reference)?;
                } else {
                    self.function_name(marked(name))?;
                }
                self.outer_call(arguments, want)?;
            }
            Expr::Paren(inner) => {
                self.expr(inner, want)?;
                self.put(0x15);
            }
            Expr::Implicit(inner) => {
                self.function_name(SINGLE)?;
                self.outer_call(std::slice::from_ref(inner), want)?;
            }
            Expr::Spill(inner) => {
                self.function_name(ANCHOR)?;
                self.outer_call(std::slice::from_ref(inner), want)?;
            }
            Expr::Unparsed(_) => return None,
        }
        Some(())
    }

    fn number(&mut self, number: f64) {
        let tokens = &mut self.output.tokens;
        if (0.0..=65_535.0).contains(&number) && number.fract() == 0.0 {
            tokens.put_u8(0x1E);
            tokens.put_u16(number as u16);
        } else {
            tokens.put_u8(0x1F);
            tokens.put_f64(number);
        }
    }

    fn text(&mut self, text: &str) -> Option<()> {
        let count = u8::try_from(text.encode_utf16().count()).ok()?;
        let tokens = &mut self.output.tokens;
        tokens.put_u8(0x17);
        match self.target.layout {
            Layout::Biff8 => {
                tokens.put(&[count, 1]);
            }
            Layout::Biff12 => tokens.put_u16(u16::from(count)),
        }
        tokens.put_utf16(text);
        Some(())
    }

    fn array(&mut self, array: &ArrayLiteral, want: Want) -> Option<()> {
        let class = if want.reference {
            Class::Array
        } else {
            want.value
        };
        let layout = self.target.layout;
        self.put(class as u8);
        let padding = self.output.tokens.len() + layout.array_padding();
        self.output.tokens.resize(padding, 0);
        let extra = &mut self.output.extra;
        match layout {
            Layout::Biff8 => {
                extra.put_u8(u8::try_from(array.columns.checked_sub(1)?).ok()?);
                extra.put_u16(u16::try_from(array.rows.checked_sub(1)?).ok()?);
            }
            Layout::Biff12 => {
                extra.put_u32(u32::try_from(array.rows).ok()?);
                extra.put_u32(u32::try_from(array.columns).ok()?);
            }
        }
        for cell in &array.cells {
            constant(cell, layout, extra)?;
        }
        Some(())
    }

    fn frame(&self, has_sheet: bool) -> Frame {
        let is_shifted = match self.target.kind {
            Kind::Cell | Kind::Array => false,
            Kind::Name => true,
            Kind::Rule | Kind::List => !has_sheet,
        };
        Frame {
            layout: self.target.layout,
            origin: is_shifted.then_some(self.target.origin),
        }
    }

    fn reference(&mut self, reference: &RangeRef, want: Want) -> Option<()> {
        let class = want.of_reference() as u8;
        let frame = self.frame(reference.sheets.is_some());
        let base = match &reference.sheets {
            Some(sheets) => {
                let link = self.target.registry.link(sheets)?;
                self.put(class | if reference.end.is_some() { 0x1B } else { 0x1A });
                self.output.tokens.put_u16(link);
                None
            }
            None if frame.origin.is_some() => Some(0x0C),
            None => Some(0x04),
        };
        if let Some(base) = base {
            self.put(class | (base + u8::from(reference.end.is_some())));
        }
        let tokens = &mut self.output.tokens;
        match reference.end {
            Some(end) => frame.put_area(reference.start, end, tokens),
            None => frame.put_cell(reference.start, tokens),
        }
    }

    fn broken(&mut self, sheets: Option<&SheetSpec>, want: Want) -> Option<()> {
        let class = want.of_reference() as u8;
        match sheets {
            Some(sheets) => {
                let link = self.target.registry.link(sheets)?;
                self.put(class | 0x1C);
                self.output.tokens.put_u16(link);
            }
            None => self.put(class | 0x0A),
        }
        let end = self.output.tokens.len() + self.target.layout.cell_size();
        self.output.tokens.resize(end, 0);
        Some(())
    }

    fn is_parameter(&self, name: &str) -> bool {
        let mut known = self.parameters.iter();
        known.any(|known| known.eq_ignore_ascii_case(name))
    }

    fn name(&mut self, sheets: Option<&SheetSpec>, name: &str, class: Class) -> Option<()> {
        let link = if sheets.is_none() && self.is_parameter(name) {
            let registry = &mut self.target.registry;
            registry.function(&format!("_xlpm.{name}"))?
        } else {
            self.target.registry.name(sheets, name)?
        };
        self.link(link, class);
        Some(())
    }

    /// Имя функции перед её параметрами.
    fn function_name(&mut self, name: &str) -> Option<()> {
        let link = self.target.registry.function(name)?;
        self.link(link, Class::Reference);
        Some(())
    }

    fn link(&mut self, link: NameLink, class: Class) {
        let tokens = &mut self.output.tokens;
        match link {
            NameLink::Own(index) => {
                tokens.put_u8(class as u8 | 0x03);
                tokens.put_u32(index);
            }
            NameLink::Outer(link, index) => {
                tokens.put_u8(class as u8 | 0x19);
                tokens.put_u16(link);
                tokens.put_u32(index);
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr, want: Want) -> Option<()> {
        let is_reference = matches!(
            op,
            BinaryOp::Range | BinaryOp::Intersection | BinaryOp::Union
        );
        if !is_reference {
            self.expr(left, want.operand())?;
            self.expr(right, want.operand())?;
            self.put(operator(op));
            return Some(());
        }
        // Составная ссылка идёт за токеном с её длиной в байтах.
        self.put(want.of_reference() as u8 | 0x09);
        let place = self.output.tokens.len();
        self.output.tokens.put_u16(0);
        self.parts(op, left, right, want.part())?;
        self.patch(place, self.output.tokens.len() - place - 2)
    }

    /// Вложенные операторы ссылок общего токена не повторяют.
    fn parts(&mut self, op: BinaryOp, left: &Expr, right: &Expr, want: Want) -> Option<()> {
        for side in [left, right] {
            match side {
                Expr::Binary(
                    inner @ (BinaryOp::Range | BinaryOp::Intersection | BinaryOp::Union),
                    left,
                    right,
                ) => self.parts(*inner, left, right, want)?,
                _ => self.expr(side, want)?,
            }
        }
        self.put(operator(op));
        Some(())
    }

    /// Вписывает длину на место, оставленное заранее.
    fn patch(&mut self, place: usize, value: usize) -> Option<()> {
        let value = u16::try_from(value).ok()?.to_le_bytes();
        let target = self.output.tokens.get_mut(place..place + 2)?;
        target.copy_from_slice(&value);
        Some(())
    }

    fn call(&mut self, name: &str, arguments: &[Expr], want: Want) -> Option<()> {
        let stored = ro_calc::catalog::find(name).map_or(name, |entry| entry.file_name);
        let last = self.target.layout.last_function();
        let known = catalog::by_name(stored);
        // Функции «Пакета анализа» старая книга берёт у надстройки, а
        // остальные функции Excel 2007 знает по имени с приставкой.
        let late = known.filter(|function| function.id > last);
        let late = late.map(|function| {
            if function.is_toolpak() {
                format!("_xll.{stored}")
            } else {
                format!("_xlfn.{stored}")
            }
        });
        let stored = late.as_deref().unwrap_or(stored);
        let known = known.filter(|function| function.id <= last);
        match known {
            Some(function) if function.fixed.is_none_or(|count| count == arguments.len()) => {
                self.own_call(function, arguments, want)
            }
            _ => {
                self.function_name(stored)?;
                let visible = self.parameters.len();
                self.declare(name, arguments);
                let done = self.outer_call(arguments, want);
                self.parameters.truncate(visible);
                done
            }
        }
    }

    /// Имена, которые вводят LET и LAMBDA.
    fn declare(&mut self, name: &str, arguments: &[Expr]) {
        let step = match name {
            "LET" => 2,
            "LAMBDA" => 1,
            _ => return,
        };
        let declared = arguments.len().saturating_sub(1);
        for argument in arguments[..declared].iter().step_by(step) {
            match argument {
                Expr::Name { name, .. } => self.parameters.push(name.clone()),
                Expr::Structured(StructuredRef {
                    table: None,
                    columns: Some((name, None)),
                    ..
                }) => self.parameters.push(name.clone()),
                _ => {}
            }
        }
    }

    /// Вызов по имени. Имя уже записано и считается первым параметром.
    fn outer_call<T: std::borrow::Borrow<Expr>>(
        &mut self,
        arguments: &[T],
        want: Want,
    ) -> Option<()> {
        let count = u8::try_from(arguments.len() + 1).ok()?;
        for argument in arguments {
            match argument.borrow() {
                // Необязательный параметр LAMBDA объявлен именем с префиксом.
                Expr::Structured(StructuredRef {
                    table: None,
                    items,
                    columns: Some((name, None)),
                }) if items.is_empty() => self.function_name(&format!("_xlop.{name}"))?,
                other => self.expr(other, want.parameter(b'X'))?,
            }
        }
        self.put(want.of_reference() as u8 | 0x02);
        self.put(count);
        self.output.tokens.put_u16(0xFF);
        Some(())
    }

    fn own_call(&mut self, function: &Function, arguments: &[Expr], want: Want) -> Option<()> {
        let class = if function.returns_reference() {
            want.of_reference()
        } else {
            want.value
        } as u8;
        match function.name {
            "IF" | "IFERROR" if arguments.len() >= 2 => {
                self.branches(function, arguments, want)?;
            }
            "CHOOSE" if arguments.len() >= 2 => self.choice(function, arguments, want)?,
            _ => {
                for (index, argument) in arguments.iter().enumerate() {
                    self.expr(argument, want.parameter(function.class(index)))?;
                }
            }
        }
        if function.fixed.is_some() {
            self.put(class | 0x01);
        } else {
            self.put(class | 0x02);
            self.put(u8::try_from(arguments.len()).ok()?);
        }
        self.output.tokens.put_u16(function.id);
        Some(())
    }

    /// Токен перехода и место под его длину.
    fn jump(&mut self, kind: u8) -> usize {
        self.output.tokens.put(&[0x19, kind, 0, 0]);
        self.output.tokens.len() - 2
    }

    /// Дописывает переходы к концу вызова: до последнего байта его токена.
    fn finish(&mut self, jumps: &[usize], call: usize) -> Option<()> {
        let end = self.output.tokens.len() + call;
        for place in jumps {
            self.patch(*place, end - (place + 2) - 1)?;
        }
        Some(())
    }

    /// IF и IFERROR: лишняя ветвь пропускается по длине.
    fn branches(&mut self, function: &Function, arguments: &[Expr], want: Want) -> Option<()> {
        let (condition, rest) = arguments.split_first()?;
        self.expr(condition, want.parameter(function.class(0)))?;
        let is_condition = function.name == "IF";
        let skip = self.jump(if is_condition { 0x02 } else { 0x80 });
        let mut jumps = Vec::new();
        for (index, branch) in rest.iter().enumerate() {
            self.expr(branch, want.parameter(function.class(index + 1)))?;
            jumps.push(self.jump(0x08));
            if index == 0 {
                self.patch(skip, self.output.tokens.len() - skip - 2)?;
            }
        }
        self.finish(&jumps, if is_condition { 4 } else { 3 })
    }

    fn choice(&mut self, function: &Function, arguments: &[Expr], want: Want) -> Option<()> {
        let (index, options) = arguments.split_first()?;
        self.expr(index, want.parameter(function.class(0)))?;
        self.output.tokens.put(&[0x19, 0x04]);
        self.output
            .tokens
            .put_u16(u16::try_from(options.len()).ok()?);
        // Первое смещение ведёт за таблицу, остальные считаются от её начала.
        let table = self.output.tokens.len();
        let size = (options.len() + 1) * 2;
        self.output.tokens.resize(table + size, 0);
        self.patch(table, size)?;
        let mut jumps = Vec::new();
        for (index, option) in options.iter().enumerate() {
            self.expr(option, want.parameter(function.class(index + 1)))?;
            jumps.push(self.jump(0x08));
            let passed = self.output.tokens.len() - table;
            self.patch(table + (index + 1) * 2, passed)?;
        }
        self.finish(&jumps, 4)
    }

    fn structured(&mut self, reference: &StructuredRef, want: Want) -> Option<()> {
        if self.target.layout == Layout::Biff8 {
            return None;
        }
        let listed = self.target.registry.table(reference)?;
        let rows = match reference.items[..] {
            [] | [StructuredItem::Data] => 0x00,
            [StructuredItem::All] => 0x01,
            [StructuredItem::Headers] => 0x02,
            [StructuredItem::Headers, StructuredItem::Data] => 0x06,
            [StructuredItem::Totals] => 0x08,
            [StructuredItem::Data, StructuredItem::Totals] => 0x0C,
            [StructuredItem::ThisRow] => 0x10,
            _ => return None,
        };
        let (kind, (first, last)) = match listed.columns {
            None => (0, (0, 0)),
            Some((first, last)) if first == last => (1, (first, last)),
            Some(columns) => (2, columns),
        };
        let class: u16 = match want.of_reference() {
            Class::Reference => 0,
            Class::Value => 1,
            Class::Array => 2,
        };
        let tokens = &mut self.output.tokens;
        tokens.put(&[0x18, 0x19]);
        tokens.put_u16(listed.link);
        tokens.put_u16(kind | rows << 2 | class << 10);
        tokens.put_u32(listed.id);
        tokens.put_u16(first);
        tokens.put_u16(last);
        Some(())
    }
}

fn operator(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Add => 0x03,
        BinaryOp::Subtract => 0x04,
        BinaryOp::Multiply => 0x05,
        BinaryOp::Divide => 0x06,
        BinaryOp::Power => 0x07,
        BinaryOp::Concat => 0x08,
        BinaryOp::Less => 0x09,
        BinaryOp::LessEqual => 0x0A,
        BinaryOp::Equal => 0x0B,
        BinaryOp::GreaterEqual => 0x0C,
        BinaryOp::Greater => 0x0D,
        BinaryOp::NotEqual => 0x0E,
        BinaryOp::Intersection => 0x0F,
        BinaryOp::Union => 0x10,
        BinaryOp::Range => 0x11,
    }
}

/// Ошибка внутри формулы. Замена на похожую изменила бы вычисление.
fn code_of(kind: ErrorKind) -> Option<u8> {
    let code = error_code(kind);
    (crate::error_of(code) == Some(kind)).then_some(code)
}

fn constant(value: &Value, layout: Layout, output: &mut Vec<u8>) -> Option<()> {
    let is_old = layout == Layout::Biff8;
    match value {
        Value::Number(number) => {
            output.put_u8(if is_old { 0x01 } else { 0x00 });
            output.put_f64(*number);
        }
        Value::Text(text) => {
            let count = text.encode_utf16().count();
            if count > 255 {
                return None;
            }
            output.put_u8(if is_old { 0x02 } else { 0x01 });
            output.put_u16(count as u16);
            if is_old {
                output.put_u8(1);
            }
            output.put_utf16(text);
        }
        Value::Bool(value) => {
            output.put(&[if is_old { 0x04 } else { 0x02 }, u8::from(*value)]);
            if is_old {
                output.put(&[0; 7]);
            }
        }
        Value::Error(kind) => {
            output.put(&[if is_old { 0x10 } else { 0x04 }, code_of(*kind)?]);
            output.put(if is_old { &[0; 7] } else { &[0; 3] });
        }
        _ => return None,
    }
    Some(())
}

/// Служебные функции знаков `@` и `#`.
const SINGLE: &str = "_xlfn.SINGLE";
const ANCHOR: &str = "_xlfn.ANCHORARRAY";

/// При разборе приставка теряется, а без неё Excel эти функции не узнает.
fn marked(name: &str) -> &str {
    let is = |full: &str| full.trim_start_matches("_xlfn.").eq_ignore_ascii_case(name);
    [SINGLE, ANCHOR]
        .into_iter()
        .find(|full| is(full))
        .unwrap_or(name)
}
