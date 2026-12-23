use crate::ErrorKind;
use crate::value::Value;

/// Координата с признаком абсолютной. Значение всегда хранится с нуля.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Axis {
    pub index: u32,
    pub absolute: bool,
}

/// Угол диапазона. Отсутствующая координата означает всю строку или столбец.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Corner {
    pub row: Option<Axis>,
    pub column: Option<Axis>,
}

/// Листы ссылки: `[книга]Первый:Последний!`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SheetSpec {
    /// Имя или номер внешней книги.
    pub book: Option<String>,
    pub first: String,
    pub last: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RangeRef {
    pub sheets: Option<SheetSpec>,
    pub start: Corner,
    pub end: Option<Corner>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StructuredItem {
    All,
    Data,
    Headers,
    Totals,
    ThisRow,
}

/// Ссылка на часть таблицы: `Продажи[[#Headers],[Цена]:[Итог]]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StructuredRef {
    pub table: Option<String>,
    pub items: Vec<StructuredItem>,
    pub columns: Option<(String, Option<String>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Plus,
    Minus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Concat,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    /// Двоеточие между произвольными ссылками: `A1:INDEX(B:B,3)`.
    Range,
    /// Пробел.
    Intersection,
    /// Запятая внутри скобок.
    Union,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArrayLiteral {
    pub rows: usize,
    pub columns: usize,
    pub cells: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(ErrorKind),
    /// Пропущенный аргумент.
    Missing,
    Array(ArrayLiteral),
    Reference(RangeRef),
    /// Разрушенная ссылка с листом: `Лист1!#REF!`.
    BrokenReference(Option<SheetSpec>),
    Name {
        sheets: Option<SheetSpec>,
        name: String,
    },
    /// Встроенная функция без вызова, переданная как аргумент.
    Function(&'static str),
    Structured(StructuredRef),
    Unary(UnaryOp, Box<Expr>),
    Percent(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// Вызов по каноническому английскому имени в верхнем регистре.
    Call(String, Vec<Expr>),
    /// Вызов значения: `LAMBDA(x,x+1)(2)`.
    Invoke(Box<Expr>, Vec<Expr>),
    Paren(Box<Expr>),
    /// Явное пересечение `@`.
    Implicit(Box<Expr>),
    /// Весь диапазон разлива `A1#`.
    Spill(Box<Expr>),
    /// Запись из файла, которую движок не разобрал. Хранится дословно.
    Unparsed(String),
}

impl Expr {
    /// Обходит дерево сверху вниз.
    pub fn visit(&self, action: &mut impl FnMut(&Expr)) {
        action(self);
        match self {
            Self::Unary(_, inner)
            | Self::Percent(inner)
            | Self::Paren(inner)
            | Self::Implicit(inner)
            | Self::Spill(inner) => inner.visit(action),
            Self::Binary(_, left, right) => {
                left.visit(action);
                right.visit(action);
            }
            Self::Call(_, arguments) => {
                for argument in arguments {
                    argument.visit(action);
                }
            }
            Self::Invoke(callee, arguments) => {
                callee.visit(action);
                for argument in arguments {
                    argument.visit(action);
                }
            }
            _ => {}
        }
    }

    /// Перестраивает дерево снизу вверх.
    pub fn transform(self, change: &mut impl FnMut(Expr) -> Expr) -> Expr {
        let inner = |expr: Box<Expr>, change: &mut _| Box::new(expr.transform(change));
        let list = |items: Vec<Expr>, change: &mut _| -> Vec<Expr> {
            items
                .into_iter()
                .map(|item| item.transform(change))
                .collect()
        };
        let rebuilt = match self {
            Self::Unary(op, expr) => Self::Unary(op, inner(expr, change)),
            Self::Percent(expr) => Self::Percent(inner(expr, change)),
            Self::Paren(expr) => Self::Paren(inner(expr, change)),
            Self::Implicit(expr) => Self::Implicit(inner(expr, change)),
            Self::Spill(expr) => Self::Spill(inner(expr, change)),
            Self::Binary(op, left, right) => {
                let left = inner(left, change);
                Self::Binary(op, left, inner(right, change))
            }
            Self::Call(name, arguments) => Self::Call(name, list(arguments, change)),
            Self::Invoke(callee, arguments) => {
                let callee = inner(callee, change);
                Self::Invoke(callee, list(arguments, change))
            }
            leaf => leaf,
        };
        change(rebuilt)
    }
}
