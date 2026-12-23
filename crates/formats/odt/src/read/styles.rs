//! Стили документа и умолчания.

use std::collections::HashSet;

use ro_manuscript::{Style, StyleKind};
use ro_odf::Style as Source;

use super::{Reader, look};

/// Стили LibreOffice, у которых в Word есть двойник.
const KNOWN: [(&str, &str, &str); 14] = [
    ("Standard", "Normal", "Normal"),
    ("Default Paragraph Style", "Normal", "Normal"),
    ("Text body", "BodyText", "Body Text"),
    ("Body Text", "BodyText", "Body Text"),
    ("Title", "Title", "Title"),
    ("Subtitle", "Subtitle", "Subtitle"),
    ("Quotations", "Quote", "Quote"),
    ("Block Quotation", "Quote", "Quote"),
    ("Preformatted Text", "HTMLPreformatted", "HTML Preformatted"),
    ("Caption", "Caption", "caption"),
    ("Header", "Header", "header"),
    ("Footer", "Footer", "footer"),
    ("Footnote", "FootnoteText", "footnote text"),
    ("Endnote", "EndnoteText", "endnote text"),
];

pub(super) const KINDS: [(&str, StyleKind); 2] = [
    ("paragraph", StyleKind::Paragraph),
    ("text", StyleKind::Character),
];

impl Reader<'_> {
    pub(super) fn styles(&mut self) {
        let sheet = &self.file.styles;
        if let Some(style) = sheet.default("paragraph") {
            self.output.text = look::text(sheet, style);
            self.output.paragraph = look::paragraph(sheet, style);
            let step = style.get("paragraph", "style:tab-stop-distance");
            self.output.tab_step = step.and_then(ro_odf::units::twips);
        }
        let mut taken = HashSet::new();
        for (family, kind) in KINDS {
            for (index, style) in sheet.named(family).enumerate() {
                let (id, name) = names(style, kind, index);
                // Повтор имени Word считает повреждением.
                let id = match taken.insert(id.clone()) {
                    true => id,
                    false => format!(
                        "odt{}{index}",
                        if kind == StyleKind::Character {
                            "c"
                        } else {
                            ""
                        }
                    ),
                };
                taken.insert(id.clone());
                self.styles.insert((family, style.name.clone()), id.clone());
                self.output.styles.push(Style {
                    is_default: id == "Normal",
                    id,
                    name,
                    kind,
                    ..Style::default()
                });
            }
        }
        // Предок может стоять в файле позже потомка.
        let mut place = 0;
        for (family, kind) in KINDS {
            for source in sheet.named(family) {
                let link = |name: Option<&str>| {
                    let key = (family, name?.to_owned());
                    self.styles.get(&key).cloned()
                };
                let parent = link(source.parent.as_deref());
                let next = link(source.own("style:next-style-name"));
                let style = &mut self.output.styles[place];
                style.parent = parent.filter(|parent| *parent != style.id);
                style.next = next.filter(|_| kind == StyleKind::Paragraph);
                style.text = look::text(sheet, source);
                if kind == StyleKind::Paragraph {
                    style.paragraph = look::paragraph(sheet, source);
                    let level = source.own("style:default-outline-level");
                    let level = level.and_then(|level| level.parse::<u8>().ok());
                    let level = level.filter(|level| (1..=9).contains(level));
                    style.paragraph.outline = level.map(|level| level - 1);
                }
                place += 1;
            }
        }
    }

    /// Имя стиля в документе.
    pub(super) fn style(&self, family: &'static str, name: &str) -> Option<String> {
        self.styles.get(&(family, name.to_owned())).cloned()
    }
}

fn names(style: &Source, kind: StyleKind, index: usize) -> (String, String) {
    let title = style.title.as_str();
    if kind == StyleKind::Paragraph {
        let mut known = KNOWN.iter();
        if let Some((_, id, name)) = known.find(|(own, _, _)| *own == title) {
            return ((*id).to_owned(), (*name).to_owned());
        }
        let number = title.strip_prefix("Heading ");
        let number = number.and_then(|number| number.parse::<u8>().ok());
        if let Some(number) = number.filter(|number| (1..=9).contains(number)) {
            return (format!("Heading{number}"), format!("heading {number}"));
        }
    }
    let is_letter = |symbol: &char| symbol.is_ascii_alphanumeric();
    let id: String = title.chars().filter(is_letter).collect();
    let is_plain = title.is_ascii() && !id.is_empty();
    let id = match (is_plain, kind) {
        (true, _) => id,
        (false, StyleKind::Paragraph) => format!("odt{index}"),
        (false, StyleKind::Character) => format!("odtc{index}"),
    };
    (id, title.to_owned())
}
