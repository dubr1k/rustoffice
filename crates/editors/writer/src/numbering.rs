//! Нумерация списков. Номера вычисляются по порядку абзацев, а не хранятся в
//! тексте, поэтому вставка и удаление пункта сразу меняют следующие.

use std::collections::{BTreeMap, BTreeSet};

use ro_session::Lane;

use crate::Paragraph;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum NumberStyle {
    #[default]
    Decimal,
    /// 01, 02, 03.
    DecimalZero,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    RussianLower,
    RussianUpper,
    Bullet,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ListLevel {
    pub start: u32,
    pub style: NumberStyle,
    /// Образец номера: `%1.%2)` или сам маркер.
    pub pattern: String,
    /// Отступы в двадцатых долях пункта.
    pub indent_start: Option<i32>,
    pub indent_first: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct List {
    /// Списки с одним определением продолжают общую нумерацию.
    pub definition: String,
    pub levels: Vec<ListLevel>,
    /// Уровни, которые этот список начинает заново.
    pub restarts: Vec<(u8, u32)>,
    /// Уровни, закреплённые за стилями абзацев.
    pub linked: Vec<(u8, String)>,
}

/// Списки документа по идентификатору.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbering {
    pub lists: BTreeMap<String, List>,
    /// Все определения файла, в том числе те, на которые не ссылается ни один
    /// список.
    pub definitions: BTreeSet<String>,
}

impl List {
    /// С какого номера начинается уровень.
    fn start(&self, level: usize) -> u32 {
        let own = self.restarts.iter();
        let mut own = own.filter(|(known, _)| usize::from(*known) == level);
        let usual = self.levels.get(level).map_or(1, |level| level.start);
        own.next().map_or(usual, |(_, start)| *start)
    }
}

impl Numbering {
    pub fn level(&self, list: &str, level: u8) -> Option<&ListLevel> {
        self.lists.get(list)?.levels.get(usize::from(level))
    }

    /// Незанятый номер списка.
    pub(crate) fn free_id(&self, lane: Lane) -> String {
        next(self.lists.keys(), lane)
    }

    /// Незанятый номер определения.
    pub(crate) fn free_definition(&self, lane: Lane) -> String {
        let used = self.lists.values().map(|list| &list.definition);
        next(self.definitions.iter().chain(used), lane)
    }

    /// Заново проставляет номера.
    pub(crate) fn label(&self, paragraphs: &mut [Paragraph]) {
        let mut counters: BTreeMap<&str, Vec<Option<u32>>> = BTreeMap::new();
        let mut started: Vec<&str> = Vec::new();
        for paragraph in paragraphs {
            let Some(mark) = &mut paragraph.list else {
                continue;
            };
            let Some((id, list)) = self.lists.get_key_value(&mark.list) else {
                continue;
            };
            let at = usize::from(mark.level);
            let Some(level) = list.levels.get(at) else {
                continue;
            };
            let values = counters
                .entry(&list.definition)
                .or_insert_with(|| vec![None; 9]);
            values.resize(values.len().max(at + 1), None);
            if !started.contains(&id.as_str()) {
                started.push(id);
                for (level, _) in &list.restarts {
                    if let Some(value) = values.get_mut(usize::from(*level)) {
                        *value = None;
                    }
                }
            }
            values[at] = Some(match values[at] {
                Some(value) => value.saturating_add(1),
                None => list.start(at),
            });
            values[at + 1..].fill(None);
            mark.number = values[at].unwrap_or_default();
            mark.label = render(list, level, values);
        }
    }
}

/// Следующий номер после наибольшего.
fn next<'a>(known: impl Iterator<Item = &'a String>, lane: Lane) -> String {
    let numbers = known.filter_map(|id| id.parse::<u32>().ok());
    // Ноль означает «без списка».
    lane.next_short(numbers.chain([0])).to_string()
}

fn render(list: &List, level: &ListLevel, values: &[Option<u32>]) -> String {
    if level.style == NumberStyle::Bullet {
        return level.pattern.chars().map(bullet).collect();
    }
    let mut output = String::new();
    let mut symbols = level.pattern.chars().peekable();
    while let Some(symbol) = symbols.next() {
        let index = symbols
            .peek()
            .filter(|_| symbol == '%')
            .and_then(|digit| digit.to_digit(10))
            .and_then(|digit| digit.checked_sub(1));
        let Some(index) = index.map(|index| index as usize) else {
            output.push(symbol);
            continue;
        };
        symbols.next();
        if let Some(level) = list.levels.get(index) {
            let value = values.get(index).copied().flatten();
            let value = value.unwrap_or_else(|| list.start(index));
            output.push_str(&number(value, level.style));
        }
    }
    output
}

/// Маркеры Symbol и Wingdings хранятся в частной области Юникода.
fn bullet(symbol: char) -> char {
    match symbol {
        '\u{F0A7}' => '▪',
        '\u{F0D8}' => '➢',
        '\u{F0FC}' => '✓',
        '\u{F0A8}' => '◻',
        '\u{F076}' => '❖',
        '\u{E000}'..='\u{F8FF}' => '•',
        other => other,
    }
}

pub(crate) fn number(value: u32, style: NumberStyle) -> String {
    const LATIN: &str = "abcdefghijklmnopqrstuvwxyz";
    const RUSSIAN: &str = "абвгдежзиклмнопрстуфхцчшщэюя";
    match style {
        NumberStyle::Decimal => value.to_string(),
        NumberStyle::DecimalZero => format!("{value:02}"),
        NumberStyle::LowerLetter => letter(value, LATIN),
        NumberStyle::UpperLetter => letter(value, LATIN).to_uppercase(),
        NumberStyle::RussianLower => letter(value, RUSSIAN),
        NumberStyle::RussianUpper => letter(value, RUSSIAN).to_uppercase(),
        NumberStyle::LowerRoman => roman(value).to_lowercase(),
        NumberStyle::UpperRoman => roman(value),
        NumberStyle::Bullet | NumberStyle::None => String::new(),
    }
}

/// После последней буквы Word удваивает их: «я», затем «аа».
fn letter(value: u32, alphabet: &str) -> String {
    let count = alphabet.chars().count() as u32;
    let Some(index) = value.checked_sub(1) else {
        return String::new();
    };
    let symbol = alphabet.chars().nth((index % count) as usize);
    symbol
        .into_iter()
        .cycle()
        .take((index / count).min(30) as usize + 1)
        .collect()
}

fn roman(value: u32) -> String {
    const PARTS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if value > 32_767 {
        return value.to_string();
    }
    let mut rest = value;
    let mut output = String::new();
    for (part, text) in PARTS {
        while rest >= part {
            output.push_str(text);
            rest -= part;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_like_word() {
        assert_eq!(number(28, NumberStyle::LowerLetter), "bb");
        assert_eq!(number(3, NumberStyle::RussianLower), "в");
        assert_eq!(number(29, NumberStyle::RussianUpper), "АА");
        assert_eq!(number(1994, NumberStyle::UpperRoman), "MCMXCIV");
        assert_eq!(number(7, NumberStyle::DecimalZero), "07");
    }
}
