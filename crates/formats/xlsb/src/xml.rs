//! Разметка SpreadsheetML: сборка тегов и чтение атрибутов.

use std::borrow::Cow;
use std::fmt::{Display, Write};
use std::str::FromStr;

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;

pub const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Начало корневого тега вместе с пространствами имён.
pub fn root(name: &str) -> String {
    format!(
        "{HEADER}<{name} xmlns=\"{}\" xmlns:r=\"{}\">",
        ns::SHEET,
        ns::REL
    )
}

/// Тег с атрибутами, который собирается по частям.
pub struct Tag {
    name: &'static str,
    text: String,
}

impl Tag {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            text: format!("<{name}"),
        }
    }

    /// Число или готовая запись без спецзнаков.
    pub fn with(mut self, name: &str, value: impl Display) -> Self {
        let _ = write!(self.text, " {name}=\"{value}\"");
        self
    }

    pub fn text(mut self, name: &str, value: &str) -> Self {
        let value = escape_attribute(value);
        let _ = write!(self.text, " {name}=\"{value}\"");
        self
    }

    pub fn maybe(self, name: &str, value: Option<impl Display>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    pub fn maybe_text(self, name: &str, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.text(name, value),
            None => self,
        }
    }

    /// Признак, который по умолчанию снят.
    pub fn on(self, name: &str, value: bool) -> Self {
        if value { self.with(name, 1) } else { self }
    }

    /// Признак, который по умолчанию установлен.
    pub fn off(self, name: &str, value: bool) -> Self {
        if value { self } else { self.with(name, 0) }
    }

    /// Собранные атрибуты с пробелом в начале.
    pub fn attributes(&self) -> &str {
        &self.text[self.name.len() + 1..]
    }

    pub fn empty(self, output: &mut String) {
        output.push_str(&self.text);
        output.push_str("/>");
    }

    pub fn open(self, output: &mut String) {
        output.push_str(&self.text);
        output.push('>');
    }

    /// Тег с уже собранным содержимым. Без него тег закрывается сразу.
    pub fn around(self, content: &str, output: &mut String) {
        if content.is_empty() {
            return self.empty(output);
        }
        let name = self.name;
        self.open(output);
        output.push_str(content);
        close(name, output);
    }
}

pub fn close(name: &str, output: &mut String) {
    let _ = write!(output, "</{name}>");
}

/// Элемент дерева с короткими обращениями к атрибутам.
#[derive(Clone, Copy)]
pub struct Element<'a> {
    pub tree: &'a XmlTree,
    pub node: NodeId,
}

impl<'a> Element<'a> {
    pub fn root(tree: &'a XmlTree) -> Self {
        Self {
            tree,
            node: tree.root(),
        }
    }

    pub fn name(self) -> &'a str {
        self.tree.local_name(self.node)
    }

    /// Вложенные элементы основного пространства имён.
    pub fn elements(self) -> impl Iterator<Item = Self> + 'a {
        let tree = self.tree;
        tree.elements(self.node)
            .filter(move |node| tree.namespace(*node) == ns::SHEET)
            .map(move |node| Self { tree, node })
    }

    pub fn all(self, name: &'static str) -> impl Iterator<Item = Self> + 'a {
        self.elements().filter(move |child| child.name() == name)
    }

    pub fn child(self, name: &'static str) -> Option<Self> {
        self.all(name).next()
    }

    pub fn attribute(self, name: &str) -> Option<Cow<'a, str>> {
        self.tree.attribute(self.node, name)
    }

    pub fn number<T: FromStr>(self, name: &str) -> Option<T> {
        self.attribute(name)?.trim().parse().ok()
    }

    pub fn flag(self, name: &str, default: bool) -> bool {
        self.attribute(name).map_or(default, |value| {
            matches!(value.as_ref(), "1" | "true" | "on")
        })
    }

    /// Атрибут связи с другой частью.
    pub fn relation(self) -> Option<String> {
        self.tree
            .attribute_ns(self.node, ns::REL, "id")
            .map(Cow::into_owned)
    }

    pub fn content(self) -> String {
        self.tree.text(self.node)
    }

    /// Номер слова из списка. Неизвестное слово и отсутствие дают `None`.
    pub fn choice(self, name: &str, words: &[&str]) -> Option<u32> {
        let value = self.attribute(name)?;
        let index = words.iter().position(|word| *word == value)?;
        Some(index as u32)
    }
}

/// Слово по номеру записи.
pub fn word(words: &'static [&'static str], index: u32) -> Option<&'static str> {
    let word = words.get(index as usize)?;
    (!word.is_empty()).then_some(*word)
}

/// Нужен ли тексту признак сохранения пробелов.
pub fn space(text: &str) -> &'static str {
    let edge = |symbol: Option<char>| symbol.is_some_and(char::is_whitespace);
    if edge(text.chars().next()) || edge(text.chars().next_back()) || text.contains('\n') {
        " xml:space=\"preserve\""
    } else {
        ""
    }
}

/// Кратчайшая запись числа, из которой читается то же самое число.
pub fn number(value: f64) -> String {
    let text = format!("{value:?}");
    match text.strip_suffix(".0") {
        Some(whole) => whole.to_owned(),
        None => text.replace('e', "E"),
    }
}
