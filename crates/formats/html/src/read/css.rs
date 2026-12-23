//! Стили, от которых зависит вид текста: атрибут `style` и простые правила
//! страницы. Office описывает так ячейки и абзацы в буфере обмена.

use std::collections::HashMap;

use ro_excerpt::{Align, Look, Script};

/// Правила вида `p`, `.xl65` и `td.xl65`.
#[derive(Default)]
pub(super) struct Sheet {
    rules: HashMap<String, Vec<String>>,
}

impl Sheet {
    pub fn add(&mut self, text: &str) {
        let text = without_comments(text);
        let mut rest = text.as_str();
        while let Some((selectors, tail)) = rest.split_once('{') {
            // Вложенные правила `@media` пропускаются целиком.
            let is_nested = selectors.trim_start().starts_with("@media");
            let end = if is_nested {
                block_end(tail)
            } else {
                tail.find('}')
            };
            let end = end.unwrap_or(tail.len());
            for selector in selectors.split(',').filter(|_| !is_nested) {
                let selector = selector.trim().to_ascii_lowercase();
                let is_simple =
                    |symbol: char| symbol.is_alphanumeric() || matches!(symbol, '.' | '-' | '_');
                if !selector.is_empty() && selector.chars().all(is_simple) {
                    let known = self.rules.entry(selector).or_default();
                    known.push(tail[..end].to_owned());
                }
            }
            rest = tail.get(end + 1..).unwrap_or_default();
        }
    }

    /// Свойства элемента: сначала общие правила, потом его собственные.
    pub fn style(&self, tag: &str, class: Option<&str>, own: Option<&str>) -> Style {
        let mut style = Style::default();
        let mut apply = |name: &str| {
            for rule in self.rules.get(name).into_iter().flatten() {
                style.declare(rule);
            }
        };
        apply(tag);
        for class in class.unwrap_or_default().split_ascii_whitespace() {
            let class = class.to_ascii_lowercase();
            apply(&format!(".{class}"));
            apply(&format!("{tag}.{class}"));
        }
        style.declare(own.unwrap_or_default());
        style
    }
}

fn without_comments(text: &str) -> String {
    let text = text.replace("<!--", "").replace("-->", "");
    let mut output = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some((before, tail)) = rest.split_once("/*") {
        output.push_str(before);
        rest = tail.split_once("*/").map_or("", |(_, tail)| tail);
    }
    output + rest
}

fn block_end(text: &str) -> Option<usize> {
    let mut depth = 1_usize;
    text.bytes().position(|byte| {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        depth == 0
    })
}

/// Известные свойства. `None` — не задано.
#[derive(Default)]
pub(super) struct Style {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub script: Option<Option<Script>>,
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
    pub background: Option<Option<[u8; 3]>>,
    pub font: Option<String>,
    pub align: Option<Align>,
    pub is_hidden: bool,
    /// Пробелы и переводы строк сохраняются.
    pub is_preserved: Option<bool>,
    /// Уровень пункта, как его записывает Word, с единицы.
    pub word_level: Option<u8>,
    /// Готовый маркер пункта Word: в текст он не входит.
    pub is_marker: bool,
}

impl Style {
    fn declare(&mut self, text: &str) {
        for part in text.split(';') {
            if let Some((name, value)) = part.split_once(':') {
                let value = value.trim().trim_end_matches("!important").trim();
                self.set(&name.trim().to_ascii_lowercase(), value);
            }
        }
    }

    fn set(&mut self, name: &str, value: &str) {
        let lower = value.to_ascii_lowercase();
        match name {
            "font-weight" => {
                self.bold = match &*lower {
                    "bold" | "bolder" => Some(true),
                    "normal" | "lighter" => Some(false),
                    _ => lower.parse::<u16>().ok().map(|weight| weight >= 600),
                };
            }
            "font-style" => self.italic = Some(lower != "normal"),
            "text-decoration" | "text-decoration-line" => {
                self.underline = Some(lower.contains("underline"));
                self.strike = Some(lower.contains("line-through"));
            }
            "vertical-align" => {
                self.script = match &*lower {
                    "super" => Some(Some(Script::Above)),
                    "sub" => Some(Some(Script::Below)),
                    "baseline" => Some(None),
                    _ => self.script,
                };
            }
            "font-size" => self.size = length(&lower).or(self.size),
            "color" => self.color = color(&lower).or(self.color),
            "background" | "background-color" => {
                let first = lower.split_ascii_whitespace().next().unwrap_or_default();
                let whole = if lower.starts_with("rgb") {
                    &lower
                } else {
                    first
                };
                match color(whole) {
                    Some(color) => self.background = Some(Some(color)),
                    None if whole == "none" || whole == "transparent" => {
                        self.background = Some(None);
                    }
                    None => {}
                }
            }
            "font-family" => {
                let first = value.split(',').next().unwrap_or_default();
                let first = first.trim().trim_matches(['"', '\'']).trim();
                // Имена системных наборов браузера в документе бесполезны.
                let is_named = !first.is_empty()
                    && first.len() < 100
                    && !first.starts_with('-')
                    && !matches!(
                        &*first.to_ascii_lowercase(),
                        "inherit" | "initial" | "serif" | "sans-serif" | "monospace" | "system-ui"
                    );
                if is_named {
                    self.font = Some(first.to_owned());
                }
            }
            "text-align" => self.align = align(&lower),
            "display" => self.is_hidden |= lower == "none",
            "mso-hide" => self.is_hidden |= lower == "all",
            "white-space" => self.is_preserved = Some(lower.starts_with("pre")),
            "mso-list" => {
                if lower.contains("ignore") {
                    self.is_marker = true;
                } else {
                    let mut words = lower.split_ascii_whitespace();
                    let level = words.find_map(|word| word.strip_prefix("level"));
                    self.word_level = level.and_then(|level| level.parse().ok());
                }
            }
            _ => {}
        }
    }

    pub fn apply(&self, look: &mut Look) {
        look.bold = self.bold.unwrap_or(look.bold);
        look.italic = self.italic.unwrap_or(look.italic);
        // Черту родителя вложенный элемент снять не может.
        look.underline |= self.underline == Some(true);
        look.strike |= self.strike == Some(true);
        look.script = self.script.unwrap_or(look.script);
        look.size = self.size.or(look.size);
        look.color = self.color.or(look.color);
        look.background = self.background.unwrap_or(look.background);
        if self.font.is_some() {
            look.font.clone_from(&self.font);
        }
    }
}

pub(super) fn align(text: &str) -> Option<Align> {
    match text.trim().to_ascii_lowercase().as_str() {
        "left" | "start" => Some(Align::Start),
        "center" | "middle" => Some(Align::Center),
        "right" | "end" => Some(Align::End),
        "justify" => Some(Align::Justify),
        _ => None,
    }
}

/// Размер в пунктах. Относительные размеры не переводятся.
fn length(text: &str) -> Option<f32> {
    let split = text.find(|symbol: char| symbol.is_alphabetic() || symbol == '%')?;
    let value: f32 = text[..split].trim().parse().ok()?;
    let points = match &text[split..] {
        "pt" => value,
        "px" => value * 0.75,
        "pc" => value * 12.0,
        "in" => value * 72.0,
        "cm" => value * 72.0 / 2.54,
        "mm" => value * 72.0 / 25.4,
        _ => return None,
    };
    (1.0..=1638.0).contains(&points).then_some(points)
}

pub(super) fn color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    if let Some(digits) = text.strip_prefix('#') {
        let bits = u32::from_str_radix(digits, 16).ok()?;
        let byte = |shift: u32| (bits >> shift) as u8;
        return match digits.len() {
            6 => Some([byte(16), byte(8), byte(0)]),
            8 => Some([byte(24), byte(16), byte(8)]),
            3 => Some([8, 4, 0].map(|shift| ((bits >> shift) as u8 & 15) * 17)),
            _ => None,
        };
    }
    if let Some(inside) = text.strip_prefix("rgb") {
        let inside = inside.trim_start_matches('a').trim();
        let inside = inside.strip_prefix('(')?.strip_suffix(')')?;
        let parts = inside
            .split([',', ' ', '/'])
            .filter(|part| !part.is_empty());
        let numbers: Vec<f32> = parts.map_while(|part| part.parse().ok()).collect();
        // Прозрачный цвет не виден.
        if numbers.get(3).is_some_and(|alpha| *alpha == 0.0) {
            return None;
        }
        let [red, green, blue] = *numbers.first_chunk::<3>()?;
        return Some([red, green, blue].map(|value| value.round().clamp(0.0, 255.0) as u8));
    }
    const NAMED: [(&str, u32); 18] = [
        ("black", 0),
        ("windowtext", 0),
        ("white", 0xFFFFFF),
        ("window", 0xFFFFFF),
        ("red", 0xFF0000),
        ("green", 0x008000),
        ("lime", 0x00FF00),
        ("blue", 0x0000FF),
        ("yellow", 0xFFFF00),
        ("aqua", 0x00FFFF),
        ("fuchsia", 0xFF00FF),
        ("gray", 0x808080),
        ("silver", 0xC0C0C0),
        ("maroon", 0x800000),
        ("navy", 0x000080),
        ("purple", 0x800080),
        ("teal", 0x008080),
        ("orange", 0xFFA500),
    ];
    let (_, bits) = NAMED.iter().find(|(name, _)| *name == text)?;
    Some([(bits >> 16) as u8, (bits >> 8) as u8, *bits as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_sizes_are_read() {
        assert_eq!(color("#1f2328"), Some([0x1F, 0x23, 0x28]));
        assert_eq!(color("#abc"), Some([0xAA, 0xBB, 0xCC]));
        assert_eq!(color("rgb(1, 2, 3)"), Some([1, 2, 3]));
        assert_eq!(color("rgba(1, 2, 3, 0)"), None);
        assert_eq!(length("16px"), Some(12.0));
        assert_eq!(length("1.2em"), None);
    }

    #[test]
    fn office_classes_describe_cells() {
        let mut sheet = Sheet::default();
        sheet.add("<!-- /* Font */ @media print { .xl65 { color: red } }\n.xl65, td {font-weight:700; background:#FFFF00 none;} -->");
        let style = sheet.style("td", Some("xl65"), Some("font-style:italic"));
        assert_eq!(style.bold, Some(true));
        assert_eq!(style.italic, Some(true));
        assert_eq!(style.color, None);
        assert_eq!(style.background, Some(Some([255, 255, 0])));
    }
}
