//! Текст записанного макроса: строки, литералы и блоки `With`.

use std::ops::Range;

use ro_i18n::{Language, Phrase, tr};

/// Длиннее строка записывается по частям.
pub(super) const MAX_LITERAL: usize = 1_000;
/// Больше строк редактор Office в одну процедуру не примет.
const MAX_LINES: usize = 4_000;
/// Ширина строки кода. Длиннее она переносится.
const WIDTH: usize = 160;
/// Ширина с `ChrW`: переносов в одной строке бывает не больше 24.
const PLAIN_WIDTH: usize = 900;

const FULL: Phrase = Phrase::new("Запись слишком длинная", "The recording is too long");

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Code(String),
    /// Действие, которого в объектной модели нет.
    Skipped(Phrase),
}

/// Записанные строки процедуры.
#[derive(Debug, Clone, Default)]
pub(crate) struct Script(Vec<Line>);

impl Script {
    fn push(&mut self, line: Line) {
        match self.0.len().cmp(&MAX_LINES) {
            std::cmp::Ordering::Less => self.0.push(line),
            std::cmp::Ordering::Equal => self.0.push(Line::Skipped(FULL)),
            std::cmp::Ordering::Greater => {}
        }
    }

    pub fn code(&mut self, line: impl Into<String>) {
        self.push(Line::Code(line.into()));
    }

    /// Свойства одного объекта: одно — строкой, несколько — блоком.
    pub fn with(&mut self, target: &str, members: &[String]) {
        match members {
            [] => {}
            [one] => self.code(format!("{target}{one}")),
            _ => {
                self.code(format!("With {target}"));
                for member in members {
                    self.code(format!("    {member}"));
                }
                self.code("End With");
            }
        }
    }

    fn skip(&mut self, label: Phrase) {
        let line = Line::Skipped(label);
        if self.0.last() != Some(&line) {
            self.push(line);
        }
    }

    /// Место, к которому можно вернуться.
    pub fn size(&self) -> usize {
        self.0.len()
    }

    /// Забывает начатый шаг и отмечает его пропущенным. Часть действия опаснее
    /// пропуска: удаление без вставки потеряло бы содержимое.
    pub fn settle(&mut self, size: usize, label: Phrase) {
        self.0.truncate(size);
        self.skip(label);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Сколько действий не записано.
    pub fn skipped(&self) -> usize {
        let own = self.0.iter();
        own.filter(|own| matches!(own, Line::Skipped(_))).count()
    }

    /// Тело процедуры. `is_plain` заменяет знаки вне ASCII на `ChrW`: в
    /// кодировке проекта их может не быть.
    pub fn body(&self, language: Language, is_plain: bool) -> String {
        let mut output = String::new();
        for line in &self.0 {
            let text = match line {
                Line::Code(own) => wrapped(own, is_plain),
                Line::Skipped(label) => {
                    let language = if is_plain {
                        Language::English
                    } else {
                        language
                    };
                    let label = label.get(language);
                    tr!(
                        language,
                        "' Не записано: {label}",
                        "' Not recorded: {label}"
                    )
                }
            };
            output.push_str("    ");
            output.push_str(&text);
            output.push('\n');
        }
        output
    }
}

/// Строка в записи VBA. Управляющие знаки стоят вне кавычек.
pub(super) fn literal(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run = String::new();
    let close = |run: &mut String, parts: &mut Vec<String>| {
        if !run.is_empty() {
            parts.push(format!("\"{}\"", run.replace('"', "\"\"")));
            run.clear();
        }
    };
    for letter in text.chars() {
        let code = match letter {
            '\r' => "vbCr".to_owned(),
            '\n' => "vbLf".to_owned(),
            '\t' => "vbTab".to_owned(),
            own if own.is_control() => format!("ChrW({})", u32::from(own)),
            own => {
                run.push(own);
                continue;
            }
        };
        close(&mut run, &mut parts);
        parts.push(code);
    }
    close(&mut run, &mut parts);
    match parts.is_empty() {
        true => "\"\"".to_owned(),
        false => parts.join(" & "),
    }
}

/// Части текста, каждая из которых помещается в один литерал.
pub(super) fn pieces(text: &str) -> Vec<&str> {
    let mut output = Vec::new();
    let mut rest = text;
    while let Some((end, _)) = rest.char_indices().nth(MAX_LITERAL) {
        let (part, next) = rest.split_at(end);
        output.push(part);
        rest = next;
    }
    if !rest.is_empty() {
        output.push(rest);
    }
    output
}

/// Переносит длинную строку внутри текста в кавычках.
fn wrapped(line: &str, is_plain: bool) -> String {
    let limit = if is_plain { PLAIN_WIDTH } else { WIDTH };
    let mut output = String::with_capacity(line.len());
    let (mut width, mut is_text) = (0, false);
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        if !is_text {
            output.push(letter);
            width += 1;
            is_text = letter == '"';
            continue;
        }
        if letter == '"' && letters.peek() != Some(&'"') {
            output.push('"');
            width += 1;
            is_text = false;
            continue;
        }
        if width >= limit {
            output.push_str("\" & _\n        \"");
            width = 0;
        }
        if letter == '"' {
            letters.next();
            output.push_str("\"\"");
            width += 2;
        } else if is_plain && !letter.is_ascii() {
            let mut units = [0; 2];
            for unit in letter.encode_utf16(&mut units) {
                let part = format!("\" & ChrW({unit}) & \"");
                width += part.len();
                output.push_str(&part);
            }
        } else {
            output.push(letter);
            width += 1;
        }
    }
    output
}

/// Число в записи VBA.
pub(super) fn number(value: f64) -> String {
    let size = value.abs();
    if size != 0.0 && !(1e-5..1e15).contains(&size) {
        return format!("{value:E}");
    }
    // Целое больше Long без знака типа редактор VBA не примет.
    let is_large = value.fract() == 0.0 && size > f64::from(i32::MAX);
    format!("{value}{}", if is_large { "#" } else { "" })
}

pub(super) fn truth(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

pub(super) fn rgb([red, green, blue]: [u8; 3]) -> String {
    format!("RGB({red}, {green}, {blue})")
}

/// Идущие подряд места с одинаковыми строками. Места без строк пропускаются.
pub(super) fn stretches(
    items: impl Iterator<Item = Vec<String>>,
) -> Vec<(Range<usize>, Vec<String>)> {
    let mut output: Vec<(Range<usize>, Vec<String>)> = Vec::new();
    for (at, lines) in items.enumerate() {
        if lines.is_empty() {
            continue;
        }
        match output.last_mut() {
            Some((range, known)) if range.end == at && *known == lines => range.end += 1,
            _ => output.push((at..at + 1, lines)),
        }
    }
    output
}

/// Что изменилось между двумя текстами: место, сколько знаков пропало и что
/// появилось. Из равных ответов берётся тот, после которого курсор стоит на
/// месте `caret`.
pub(super) fn difference(
    old: &[char],
    new: &[char],
    caret: usize,
) -> Option<(usize, usize, Range<usize>)> {
    if old == new {
        return None;
    }
    let same = |(one, two): &(&char, &char)| one == two;
    let head = old.iter().zip(new).take_while(same).count();
    let tail = old.iter().rev().zip(new.iter().rev());
    let tail = tail.take_while(same).count();
    let short = old.len().min(new.len());
    let grown = new.len().saturating_sub(old.len());
    // Начало правки может стоять в нескольких местах: «аа» после «а».
    let least = short.saturating_sub(tail);
    let start = match least <= head {
        true => caret.saturating_sub(grown).clamp(least, head),
        false => head,
    };
    let rest = tail.min(short - start);
    Some((start, old.len() - rest - start, start..new.len() - rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_becomes_a_vba_expression() {
        assert_eq!(literal(""), "\"\"");
        assert_eq!(literal("он сказал \"да\""), "\"он сказал \"\"да\"\"\"");
        assert_eq!(literal("\"\ta"), "\"\"\"\" & vbTab & \"a\"");
        assert_eq!(literal("a\r\r"), "\"a\" & vbCr & vbCr");
    }

    #[test]
    fn long_and_foreign_text_is_split() {
        assert_eq!(
            wrapped("X = \"aя\"\"\"", true),
            "X = \"a\" & ChrW(1103) & \"\"\"\""
        );
        let line = format!("X = \"{}\"", "a".repeat(WIDTH * 2));
        assert_eq!(wrapped(&line, false).lines().count(), 3);
        assert_eq!(pieces(&"я".repeat(MAX_LITERAL + 1)).len(), 2);
    }

    #[test]
    fn numbers_keep_their_value() {
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(3e9), "3000000000#");
        assert_eq!(number(1e300), "1E300");
    }

    #[test]
    fn the_caret_chooses_between_equal_differences() {
        let text = |own: &str| own.chars().collect::<Vec<_>>();
        let own = difference(&text("aa"), &text("aaa"), 1);
        assert_eq!(own, Some((0, 0, 0..1)));
        let own = difference(&text("abc"), &text("axc"), 2);
        assert_eq!(own, Some((1, 1, 1..2)));
        let own = difference(&text("aaa"), &text("aa"), 2);
        assert_eq!(own, Some((2, 1, 2..2)));
        assert_eq!(difference(&text("a"), &text("a"), 0), None);
    }
}
