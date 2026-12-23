//! Именованные стили абзацев. Безымянные правки поверх них остаются прямым
//! оформлением.

use std::collections::{HashMap, HashSet};

use ro_manuscript::{ParagraphLook, Style, TextLook};

use super::looks;
use crate::style::Step;
use crate::text::{Letters, Paragraph};

/// Кегль, когда его не назвал ни один стиль.
const SIZE: f64 = 12.0;

/// Стили документа по номерам в файле.
#[derive(Default)]
pub struct Styles {
    known: HashMap<u64, String>,
    /// Занятые номера и названия.
    taken: HashSet<String>,
    pub list: Vec<Style>,
}

/// Что стоит у абзаца: стиль и прямое оформление поверх него.
#[derive(Default)]
pub struct Dress {
    pub style: Option<String>,
    pub text: TextLook,
    pub paragraph: ParagraphLook,
    /// Действующий кегль.
    pub size: f64,
}

fn joined(steps: &[Step]) -> (Letters, Paragraph) {
    let steps = steps.iter().rev();
    steps.fold(Default::default(), |(letters, paragraph), step| {
        (
            Letters::step(step.message).over(letters),
            Paragraph::step(step.message).over(paragraph),
        )
    })
}

/// Встроенный стиль Word с тем же смыслом: номер и название.
fn common(name: &str) -> Option<(String, String)> {
    let lower = name.trim().to_lowercase();
    let own = |id: &str, name: &str| Some((id.to_owned(), name.to_owned()));
    match lower.as_str() {
        "title" | "название" => return own("Title", "Title"),
        "subtitle" | "подзаголовок" => return own("Subtitle", "Subtitle"),
        "caption" | "подпись" => return own("Caption", "caption"),
        _ => {}
    }
    let rest = ["heading", "заголовок"]
        .iter()
        .find_map(|start| lower.strip_prefix(start))?;
    // Первый заголовок Pages стоит без номера.
    let level = match rest.trim() {
        "" => 1,
        number => number.parse::<u8>().ok()?,
    };
    (1..=9).contains(&level).then(|| {
        let name = format!("heading {level}");
        (format!("Heading{level}"), name)
    })
}

impl Styles {
    pub fn new() -> Self {
        let normal = Style {
            id: "Normal".to_owned(),
            name: "Normal".to_owned(),
            is_default: true,
            ..Style::default()
        };
        Self {
            known: HashMap::new(),
            taken: HashSet::from(["normal".to_owned()]),
            list: vec![normal],
        }
    }

    pub fn dress(&mut self, steps: &[Step]) -> Dress {
        let named = steps.iter().position(|step| step.name().is_some());
        let named = named.unwrap_or(steps.len());
        let (whole_letters, whole) = joined(steps);
        let (letters, paragraph) = joined(&steps[..named]);
        let size = whole_letters.size.unwrap_or(SIZE);
        Dress {
            style: self.register(&steps[named..]),
            text: looks::letters(&letters, size),
            paragraph: looks::paragraph(&paragraph, &whole),
            size,
        }
    }

    /// Стиль, с которого начинается цепочка, и все его предки.
    fn register(&mut self, steps: &[Step]) -> Option<String> {
        let first = steps.first()?;
        if let Some(id) = self.known.get(&first.id) {
            return Some(id.clone());
        }
        let name = first.name()?;
        let next = steps[1..].iter().position(|step| step.name().is_some());
        let next = next.map_or(steps.len(), |own| own + 1);
        // Цепочка короткая: её длину ограничивает чтение стилей.
        let parent = self.register(&steps[next..]);
        let (whole_letters, whole) = joined(steps);
        let (letters, mut paragraph) = joined(&steps[..next]);
        let (id, name) = self.named(name.trim());
        if let Some(level) = id.strip_prefix("Heading")
            && paragraph.outline.is_none_or(|own| own == 0)
        {
            paragraph.outline = level.parse().ok();
        }
        self.known.insert(first.id, id.clone());
        self.list.push(Style {
            id: id.clone(),
            name,
            parent: Some(parent.unwrap_or_else(|| "Normal".to_owned())),
            text: looks::letters(&letters, whole_letters.size.unwrap_or(SIZE)),
            paragraph: looks::paragraph(&paragraph, &whole),
            ..Style::default()
        });
        Some(id)
    }

    /// Свободные номер и название.
    fn named(&mut self, name: &str) -> (String, String) {
        let (id, name) = common(name)
            .filter(|(_, name)| !self.taken.contains(&name.to_lowercase()))
            .unwrap_or_else(|| (format!("Pages{}", self.list.len()), name.to_owned()));
        let mut free = name.clone();
        let mut number = 2;
        while !self.taken.insert(free.to_lowercase()) {
            free = format!("{name} {number}");
            number += 1;
        }
        (id, free)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_are_known_by_their_names() {
        let id = |name: &str| common(name).map(|own| own.0);
        assert_eq!(id("Heading").as_deref(), Some("Heading1"));
        assert_eq!(id("Заголовок 3").as_deref(), Some("Heading3"));
        assert_eq!(id("Heading Red"), None);
        assert_eq!(id("Body"), None);
    }
}
