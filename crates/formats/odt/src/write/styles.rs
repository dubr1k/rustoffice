//! Общие стили и списки.

use ro_manuscript::{Level, List, Marker, Style, StyleKind};
use ro_odf::attribute;
use ro_odf::units::length;

use super::{Writer, look};

/// Имя стиля в файле. LibreOffice узнаёт встроенные стили по этим именам.
pub(super) fn name(id: &str) -> String {
    let known = [
        ("Normal", "Standard"),
        ("BodyText", "Text_20_body"),
        ("Quote", "Quotations"),
        ("HTMLPreformatted", "Preformatted_20_Text"),
        ("FootnoteText", "Footnote"),
        ("EndnoteText", "Endnote"),
    ];
    if let Some((_, name)) = known.iter().find(|(own, _)| *own == id) {
        return (*name).to_owned();
    }
    let number = id.strip_prefix("Heading");
    let number = number.and_then(|number| number.parse::<u8>().ok());
    if let Some(number) = number {
        return format!("Heading_20_{number}");
    }
    // Имя стиля — имя XML: другие знаки в нём записываются номерами.
    let mut output = String::new();
    for (index, symbol) in id.chars().enumerate() {
        let is_plain = symbol.is_ascii_alphabetic() || index > 0 && symbol.is_ascii_digit();
        match is_plain {
            true => output.push(symbol),
            false => output += &format!("_{:x}_", u32::from(symbol)),
        }
    }
    output
}

fn title(style: &Style) -> String {
    match name(&style.id).as_str() {
        "Standard" => "Default Paragraph Style".to_owned(),
        "Text_20_body" => "Text body".to_owned(),
        "Quotations" => "Quotations".to_owned(),
        "Preformatted_20_Text" => "Preformatted Text".to_owned(),
        own if own.starts_with("Heading_20_") => own.replace("_20_", " "),
        _ => style.name.clone(),
    }
}

impl Writer<'_> {
    pub(super) fn styles(&mut self) -> String {
        let manuscript = self.manuscript;
        let step = manuscript.tab_step.unwrap_or(720);
        let step = attribute("style:tab-stop-distance", &length(step));
        let mut output = format!(
            "<style:default-style style:family=\"paragraph\">{}{}</style:default-style>",
            look::paragraph(&manuscript.paragraph, &step),
            self.text_properties(&manuscript.text)
        );
        let is_default = |style: &Style| style.is_default && style.kind == StyleKind::Paragraph;
        if !manuscript.styles.iter().any(is_default) {
            output += "<style:style style:name=\"Standard\" style:family=\"paragraph\" style:class=\"text\"/>";
        }
        for style in &manuscript.styles {
            output += &self.one(style);
        }
        output
    }

    fn one(&mut self, style: &Style) -> String {
        let is_paragraph = style.kind == StyleKind::Paragraph;
        let own = match is_paragraph && style.is_default {
            true => "Standard".to_owned(),
            false => name(&style.id),
        };
        let mut output = String::from("<style:style");
        output += &attribute("style:name", &own);
        output += &attribute("style:display-name", &title(style));
        output += &attribute(
            "style:family",
            if is_paragraph { "paragraph" } else { "text" },
        );
        let known = |id: &&String| self.manuscript.style(id).is_some() && **id != style.id;
        if let Some(parent) = style.parent.as_ref().filter(known) {
            output += &attribute("style:parent-style-name", &self.style_name(parent));
        }
        if let Some(next) = style.next.as_ref().filter(known) {
            output += &attribute("style:next-style-name", &self.style_name(next));
        }
        if let Some(level) = style.paragraph.outline.filter(|level| *level < 9) {
            let level = (level + 1).to_string();
            output += &attribute("style:default-outline-level", &level);
        }
        output += ">";
        if is_paragraph {
            output += &look::paragraph(&style.paragraph, "");
        }
        output += &self.text_properties(&style.text);
        output + "</style:style>"
    }

    /// Имя стиля абзаца или символов по имени в документе.
    pub(super) fn style_name(&self, id: &str) -> String {
        match self.manuscript.style(id) {
            Some(style) if style.is_default && style.kind == StyleKind::Paragraph => {
                "Standard".to_owned()
            }
            _ => name(id),
        }
    }

    /// Заголовки без номеров: номера документа записаны списками.
    pub(super) fn outline(&self) -> String {
        let levels = (1..=9).map(|level| {
            format!("<text:outline-level-style text:level=\"{level}\" style:num-format=\"\"/>")
        });
        let levels: String = levels.collect();
        format!("<text:outline-style style:name=\"Outline\">{levels}</text:outline-style>")
    }

    pub(super) fn lists(&mut self) {
        let manuscript = self.manuscript;
        for (index, list) in manuscript.lists.iter().enumerate() {
            let mut text = format!("<text:list-style style:name=\"L{}\">", index + 1);
            let levels = list.levels.iter().take(usize::from(List::LEVELS));
            for (place, level) in levels.enumerate() {
                text += &self.level(place, level);
            }
            text += "</text:list-style>";
            self.automatic.push((text, String::new()));
        }
    }

    fn level(&mut self, place: usize, level: &Level) -> String {
        let number = place + 1;
        let look = self.text_properties(&level.look);
        let style = match look.is_empty() {
            true => String::new(),
            false => {
                let body = format!(" style:family=\"text\">{look}");
                let name = self.automatic("T", "style:style", &body);
                attribute("text:style-name", &name)
            }
        };
        let place = format!(
            "<style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\">\
             <style:list-level-label-alignment text:label-followed-by=\"listtab\"{}{}/>\
             </style:list-level-properties>",
            attribute("fo:margin-left", &length(level.start_indent)),
            attribute("fo:text-indent", &length(level.first_indent))
        );
        if level.marker == Marker::Bullet {
            // Знаки шрифта Symbol и Wingdings понятны только с этими шрифтами.
            let bullet = level.text.chars().next().unwrap_or('•');
            let bullet = match u32::from(bullet) {
                0xF000..=0xF0FF => '•',
                _ => bullet,
            };
            return format!(
                "<text:list-level-style-bullet text:level=\"{number}\"{style}{}>{place}</text:list-level-style-bullet>",
                attribute("text:bullet-char", &bullet.to_string())
            );
        }
        let format = match level.marker {
            Marker::Decimal => "1",
            Marker::PaddedDecimal => "01, 02, 03, ...",
            Marker::LowerLetter => "a",
            Marker::UpperLetter => "A",
            Marker::LowerRoman => "i",
            Marker::UpperRoman => "I",
            Marker::RussianLower => "а, б, .., аа, аб, ... (ru)",
            Marker::RussianUpper => "А, Б, .., АА, АБ, ... (ru)",
            Marker::None | Marker::Bullet => "",
        };
        let (before, shown, after) = affixes(&level.text);
        let mut output = format!("<text:list-level-style-number text:level=\"{number}\"{style}");
        output += &attribute("style:num-format", format);
        for (name, value) in [("style:num-prefix", before), ("style:num-suffix", after)] {
            if !value.is_empty() {
                output += &attribute(name, value);
            }
        }
        if shown > 1 {
            output += &attribute("text:display-levels", &shown.min(number).to_string());
        }
        output += &attribute("text:start-value", &level.start.max(1).to_string());
        format!("{output}>{place}</text:list-level-style-number>")
    }
}

/// Текст до номеров, их число и текст после: `(%1.%2)` — `(`, 2, `)`.
fn affixes(text: &str) -> (&str, usize, &str) {
    let places: Vec<usize> = text
        .match_indices('%')
        .filter(|(at, _)| {
            let next = text.as_bytes().get(at + 1);
            next.is_some_and(u8::is_ascii_digit)
        })
        .map(|(at, _)| at)
        .collect();
    match (places.first(), places.last()) {
        (Some(first), Some(last)) => (&text[..*first], places.len(), &text[last + 2..]),
        _ => (text, 0, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_split() {
        assert_eq!(affixes("(%1.%2)"), ("(", 2, ")"));
        assert_eq!(affixes("Глава %1."), ("Глава ", 1, "."));
        assert_eq!(affixes("100%"), ("100%", 0, ""));
        assert_eq!(
            (name("Heading1"), name("Мой")),
            ("Heading_20_1".into(), "_41c__43e__439_".into())
        );
    }
}
