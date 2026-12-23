//! Дерево XML поверх исходного текста.
//!
//! Узлы хранят диапазоны байтов, а не копии данных. Это позволяет найти нужный
//! фрагмент, заменить его через [`crate::Patch`] и не трогать остальное,
//! включая незнакомые расширения, порядок атрибутов и пробелы.

mod names;
mod parse;
mod tree;

pub use names::normalize_namespace;
pub use tree::{Attribute, Children, NodeId, NodeKind, XmlTree};

/// Экранирует текст элемента.
pub fn escape_text(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for symbol in text.chars() {
        match symbol {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            // Возврат каретки иначе превратится в перевод строки при чтении.
            '\r' => output.push_str("&#13;"),
            // Управляющие символы недопустимы в XML 1.0.
            c if is_forbidden(c) => output.push('\u{FFFD}'),
            c => output.push(c),
        }
    }
    output
}

/// Экранирует значение атрибута в двойных кавычках.
pub fn escape_attribute(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for symbol in escape_text(text).chars() {
        match symbol {
            '"' => output.push_str("&quot;"),
            '\n' => output.push_str("&#10;"),
            '\t' => output.push_str("&#9;"),
            c => output.push(c),
        }
    }
    output
}

fn is_forbidden(symbol: char) -> bool {
    matches!(symbol, '\u{0}'..='\u{8}' | '\u{B}' | '\u{C}' | '\u{E}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}')
}
