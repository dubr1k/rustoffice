use std::fmt;

use crate::{EquationError, parse, print};

/// Начертание букв.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Style {
    /// Обычное для переменных.
    #[default]
    Italic,
    Plain,
    Bold,
    BoldItalic,
    /// Слова внутри формулы. Пробелы в них сохраняются.
    Words,
}

/// Где стоят пределы большого оператора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Placement {
    UnderOver,
    Side,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Node {
    Text {
        text: String,
        style: Style,
    },
    Fraction {
        top: Row,
        bottom: Row,
    },
    Script {
        base: Row,
        sub: Option<Row>,
        sup: Option<Row>,
    },
    Root {
        degree: Option<Row>,
        body: Row,
    },
    /// Сумма, интеграл и другие большие операторы.
    Operator {
        symbol: char,
        placement: Placement,
        sub: Option<Row>,
        sup: Option<Row>,
        body: Row,
    },
    /// Скобки, которые растут вместе с содержимым. `None` — скобки нет.
    Fence {
        open: Option<char>,
        separator: char,
        close: Option<char>,
        parts: Vec<Row>,
    },
    /// Все строки одной длины.
    Matrix(Vec<Vec<Row>>),
    /// Уравнения друг под другом. Знак `&` отмечает место выравнивания.
    Lines(Vec<Row>),
    Function {
        name: String,
        low: Option<Row>,
        high: Option<Row>,
        body: Row,
    },
    /// Надстрочный знак: крышка, стрелка, точка.
    Accent {
        mark: char,
        body: Row,
    },
    /// Черта над содержимым или под ним.
    Bar {
        is_over: bool,
        body: Row,
    },
}

/// Узлы, которые стоят друг за другом.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Row(Vec<Node>);

/// Разделитель частей скобок, если он не задан.
pub(crate) const SEPARATOR: char = '|';

impl Row {
    pub fn nodes(&self) -> &[Node] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Соседний текст одного начертания складывается в один узел.
    pub fn push(&mut self, node: Node) {
        match (self.0.last_mut(), node) {
            (_, Node::Text { text, .. }) if text.is_empty() => {}
            (
                Some(Node::Text { text, style }),
                Node::Text {
                    text: more,
                    style: other,
                },
            ) if *style == other => text.push_str(&more),
            (_, node) => self.0.push(node),
        }
    }

    pub fn extend(&mut self, other: Row) {
        for node in other.0 {
            self.push(node);
        }
    }

    pub fn text(text: impl Into<String>, style: Style) -> Self {
        let mut row = Self::default();
        row.push(Node::Text {
            text: text.into(),
            style,
        });
        row
    }
}

impl From<Node> for Row {
    fn from(node: Node) -> Self {
        let mut row = Self::default();
        row.push(node);
        row
    }
}

/// Уравнение, которое можно записать строкой и прочитать из неё без потерь.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Equation(Row);

impl Equation {
    pub fn parse(text: &str) -> Result<Self, EquationError> {
        let row = parse::parse(text)?;
        match row.is_empty() {
            true => Err(EquationError::Empty),
            false => Ok(Self(row)),
        }
    }

    /// Принимает дерево, только если его запись читается обратно такой же.
    pub fn new(row: Row) -> Option<Self> {
        let text = print::print(&row);
        Self::parse(&text).ok().filter(|known| known.0 == row)
    }

    pub fn row(&self) -> &Row {
        &self.0
    }
}

/// Строчная запись.
impl fmt::Display for Equation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&print::print(&self.0))
    }
}
