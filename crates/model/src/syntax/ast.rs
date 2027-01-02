use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Join,
    Equal,
    /// `==` различает пустое значение и ноль.
    Identical,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(Arc<str>),
    /// `Таблица[Столбец]`, `[Мера]`.
    Column(Option<Arc<str>>, Arc<str>),
    /// Таблица в кавычках.
    Table(Arc<str>),
    /// Имя без скобок: переменная, таблица или ключевое слово функции.
    Name(Arc<str>),
    Call(Arc<str>, Vec<Option<Expr>>),
    Negative(Box<Expr>),
    Not(Box<Expr>),
    Binary(Operator, Box<Expr>, Box<Expr>),
    In(Box<Expr>, Box<Expr>),
    /// `(a, b)` слева от IN и внутри `{ }`.
    Tuple(Vec<Expr>),
    /// `{1, 2}`.
    Rows(Vec<Expr>),
    Variables(Vec<(Arc<str>, Expr)>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderBy {
    pub value: Expr,
    pub is_descending: bool,
}

/// `DEFINE … EVALUATE … ORDER BY …`.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// Меры только для этого запроса: таблица, имя, формула.
    pub measures: Vec<(Arc<str>, Arc<str>, Expr)>,
    pub variables: Vec<(Arc<str>, Expr)>,
    pub table: Expr,
    pub order: Vec<OrderBy>,
}
