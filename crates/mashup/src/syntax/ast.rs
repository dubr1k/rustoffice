use std::sync::Arc;

/// Имена с выражениями. Области видимости держат их общей ссылкой.
pub type Bindings = Arc<[(Arc<str>, Expr)]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Plus,
    Minus,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Join,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
    Coalesce,
}

impl Binary {
    pub fn sign(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Join => "&",
            Self::Equal => "=",
            Self::NotEqual => "<>",
            Self::Less => "<",
            Self::LessEqual => "<=",
            Self::Greater => ">",
            Self::GreaterEqual => ">=",
            Self::And => "and",
            Self::Or => "or",
            Self::Coalesce => "??",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    One(Expr),
    Range(Expr, Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: Arc<str>,
    pub is_optional: bool,
    pub kind: Option<TypeExpr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lambda {
    pub parameters: Vec<Parameter>,
    pub result: Option<TypeExpr>,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldType {
    pub name: Arc<str>,
    pub is_optional: bool,
    pub kind: TypeExpr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    /// Встроенное имя: `text`, `number`, `any`.
    Named(Arc<str>),
    Nullable(Box<TypeExpr>),
    List(Box<TypeExpr>),
    Record {
        fields: Vec<FieldType>,
        is_open: bool,
    },
    Table(Vec<FieldType>),
    /// Аргументы и итог. `None` — просто `type function`.
    Function(Option<Box<(Vec<FieldType>, TypeExpr)>>),
    Value(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Null,
    Logical(bool),
    Number(f64),
    Text(Arc<str>),
    Name(Arc<str>),
    List(Vec<Item>),
    Record(Bindings),
    Let(Bindings, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Function(Arc<Lambda>),
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    Is(Box<Expr>, TypeExpr),
    As(Box<Expr>, TypeExpr),
    Meta(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    /// `запись[поле]` и `таблица[столбец]`.
    Field {
        target: Box<Expr>,
        name: Arc<str>,
        is_optional: bool,
    },
    /// `таблица[[A],[B]]`.
    Project {
        target: Box<Expr>,
        names: Vec<Arc<str>>,
        is_optional: bool,
    },
    /// `список{0}` и `таблица{[Key=1]}`.
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
        is_optional: bool,
    },
    Try {
        body: Box<Expr>,
        otherwise: Option<Box<Expr>>,
        catch: Option<Box<Expr>>,
    },
    Error(Box<Expr>),
    Type(TypeExpr),
    /// `...` — место, которое автор запроса не заполнил.
    Ellipsis,
}
