//! Значения XPath и их взаимные преобразования.

use ro_codecs::xml::XmlTree;

use crate::XPathError;
use crate::node::{Node, text};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Узлы без повторов в порядке документа.
    Nodes(Vec<Node>),
    Text(String),
    Number(f64),
    Bool(bool),
}

pub fn number_of(text: &str) -> f64 {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    let digits = text.strip_prefix('-').unwrap_or(text);
    let is_plain = digits.chars().all(|c| c.is_ascii_digit() || c == '.');
    match is_plain && digits.contains(|c: char| c.is_ascii_digit()) {
        true => text.parse().unwrap_or(f64::NAN),
        false => f64::NAN,
    }
}

impl Value {
    pub fn text(&self, tree: &XmlTree) -> String {
        match self {
            Self::Nodes(nodes) => nodes
                .first()
                .map_or_else(String::new, |node| text(tree, *node)),
            Self::Text(text) => text.clone(),
            Self::Number(number) if number.is_infinite() => match *number > 0.0 {
                true => "Infinity".to_owned(),
                false => "-Infinity".to_owned(),
            },
            // Отрицательный ноль записывается без знака.
            Self::Number(number) if *number == 0.0 => "0".to_owned(),
            Self::Number(number) => number.to_string(),
            Self::Bool(flag) => flag.to_string(),
        }
    }

    pub fn number(&self, tree: &XmlTree) -> f64 {
        match self {
            Self::Number(number) => *number,
            Self::Bool(flag) => f64::from(u8::from(*flag)),
            other => number_of(&other.text(tree)),
        }
    }

    pub fn is_true(&self) -> bool {
        match self {
            Self::Nodes(nodes) => !nodes.is_empty(),
            Self::Text(text) => !text.is_empty(),
            Self::Number(number) => *number != 0.0 && !number.is_nan(),
            Self::Bool(flag) => *flag,
        }
    }

    pub fn nodes(self) -> Result<Vec<Node>, XPathError> {
        match self {
            Self::Nodes(nodes) => Ok(nodes),
            _ => Err(XPathError::Type),
        }
    }
}
