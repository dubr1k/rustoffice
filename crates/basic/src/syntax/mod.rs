//! Дерево исходного кода.

mod condition;
mod declaration;
mod expression;
mod parser;
mod statement;
#[cfg(test)]
mod tests;

use std::rc::Rc;

pub use parser::{Problem, parse};

/// Имя без учёта регистра: хранится строчными буквами.
pub type Name = Rc<str>;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64, Mark),
    Whole(i64, Mark),
    Text(Rc<str>),
    Date(f64),
    True,
    False,
    Empty,
    Null,
    Nothing,
    Me,
    Name(Name),
    /// Имя в квадратных скобках: его понимает программа-хозяин.
    Bracketed(Rc<str>),
    /// Объект ближайшего `With`.
    With,
    Member(Box<Expr>, Name),
    /// `База!Имя`
    Bang(Box<Expr>, Rc<str>),
    /// Индекс массива или вызов: по записи они не различаются.
    Call(Box<Expr>, Vec<Argument>),
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    New(Name),
    TypeOf(Box<Expr>, Name),
    AddressOf(Name),
    /// Выражение в скобках: по ссылке его не передать.
    Group(Box<Expr>),
}

/// Знак типа у числа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    Integer,
    Long,
    Huge,
    Single,
    Double,
    Currency,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Argument {
    pub name: Option<Name>,
    /// `None` — пропущенный аргумент.
    pub value: Option<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Minus,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Power,
    Multiply,
    Divide,
    Whole,
    Mod,
    Add,
    Subtract,
    Join,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Like,
    Is,
    And,
    Or,
    Xor,
    Eqv,
    Imp,
}

/// Тип, как он записан.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeName {
    /// Последняя часть имени: у `Excel.Range` это `range`.
    pub name: Name,
    pub is_new: bool,
    /// `String * 10`
    pub length: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    pub name: Name,
    pub kind: Option<TypeName>,
    /// `Some` — массив. Пустой список — динамический.
    pub bounds: Option<Vec<(Option<Expr>, Expr)>>,
    pub has_events: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Constant {
    pub name: Name,
    pub kind: Option<TypeName>,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Строка исходного текста с единицы.
    pub number: usize,
    pub statement: Statement,
}

pub type Block = Vec<Line>;

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Label(Name),
    Let(Expr, Expr),
    Set(Expr, Expr),
    Call(Expr),
    Dim(Vec<Variable>),
    /// Переменные, которые живут между вызовами.
    Static(Vec<Variable>),
    Const(Vec<Constant>),
    ReDim(Vec<Resize>),
    Erase(Vec<Expr>),
    /// Условия с блоками, последним идёт `Else`.
    If(Vec<(Expr, Block)>, Option<Block>),
    Select(Expr, Vec<Case>, Option<Block>),
    For {
        variable: Expr,
        from: Expr,
        to: Expr,
        step: Option<Expr>,
        body: Block,
        /// Строка `Next`.
        end: usize,
    },
    /// Переменная, набор, тело и строка `Next`.
    Each(Expr, Expr, Block, usize),
    Do(Loop),
    With(Expr, Block),
    GoTo(Name),
    GoSub(Name),
    Return,
    /// `On выражение GoTo метка, метка`
    OnGo(Expr, Vec<Name>, bool),
    OnError(OnError),
    Resume(Resume),
    Exit(Exit),
    End,
    Stop,
    /// `Debug.Assert`
    Assert(Expr),
    /// `Error 5`
    Raise(Expr),
    Event(Name, Vec<Argument>),
    /// `Mid(текст, 2, 3) = …`
    Mid(Expr, Expr, Option<Expr>, Expr),
    /// `LSet` и `RSet`: второе значение — прижать вправо.
    Align(Expr, Expr, bool),
    /// `Debug.Print` со значениями и разделителями.
    Print(Vec<Printed>),
    /// Работа с файлами и программами. Не исполняется.
    Blocked(Rc<str>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Printed {
    Value(Expr),
    /// Запятая: переход к следующему столбцу.
    Tab,
    /// Точка с запятой: без просвета.
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resize {
    pub target: Expr,
    pub kind: Option<TypeName>,
    pub bounds: Vec<(Option<Expr>, Expr)>,
    pub keeps: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub number: usize,
    pub tests: Vec<Test>,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    Equal(Expr),
    Between(Expr, Expr),
    Is(Binary, Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    pub condition: Option<Expr>,
    /// `Until` вместо `While`.
    pub is_until: bool,
    /// Условие стоит после тела.
    pub is_after: bool,
    /// `While … Wend`: `Exit Do` из него не выходит.
    pub is_while: bool,
    pub body: Block,
    /// Строка закрывающего слова: на ней проверяется условие после тела.
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnError {
    GoTo(Name),
    Next,
    Off,
    /// `On Error GoTo -1`
    Forget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resume {
    Same,
    Next,
    At(Name),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Procedure,
    For,
    Do,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Sub,
    Function,
    Get,
    Let,
    Set,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: Name,
    pub kind: Option<TypeName>,
    pub is_by_value: bool,
    pub is_optional: bool,
    pub is_list: bool,
    pub is_array: bool,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Procedure {
    pub name: Name,
    /// Имя, как его написал автор.
    pub title: Rc<str>,
    pub form: Form,
    pub is_private: bool,
    /// Все переменные живут между вызовами.
    pub is_static: bool,
    pub parameters: Vec<Parameter>,
    pub result: Option<TypeName>,
    pub returns_array: bool,
    pub body: Block,
    pub first: usize,
    pub last: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub name: Name,
    pub is_private: bool,
    pub fields: Vec<Variable>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Enumeration {
    pub name: Name,
    pub is_private: bool,
    pub items: Vec<(Name, Option<Expr>)>,
}

/// Модуль целиком.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Module {
    /// Переменные обязаны быть объявлены.
    pub is_explicit: bool,
    /// Нижняя граница массивов.
    pub base: i32,
    /// `Option Compare Text`
    pub compares_text: bool,
    pub variables: Vec<(Variable, bool)>,
    pub constants: Vec<(Constant, bool)>,
    pub records: Vec<Record>,
    pub enumerations: Vec<Enumeration>,
    /// Функции внешних библиотек. Вызвать их нельзя.
    pub external: Vec<Name>,
    pub events: Vec<Name>,
    pub interfaces: Vec<Name>,
    pub procedures: Vec<Procedure>,
    /// `DefInt A-Z`: тип по первой букве имени.
    pub letters: Vec<(char, char, Name)>,
}
