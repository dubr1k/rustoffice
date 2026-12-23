//! Документ со стилями Word: основа для форматов, у которых своих стилей нет.

use crate::{Edge, Leading, Manuscript, ParagraphLook, Stroke, Style, StyleKind, TextLook};

impl Manuscript {
    /// Пустой документ с обычными стилями: текст, название, шесть заголовков,
    /// цитата и код.
    pub fn standard() -> Self {
        let own = |id: &str, name: &str, text: TextLook, paragraph: ParagraphLook| Style {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: StyleKind::Paragraph,
            parent: (id != "Normal").then(|| "Normal".to_owned()),
            text,
            paragraph,
            is_default: id == "Normal",
            ..Style::default()
        };
        let mut styles = vec![own(
            "Normal",
            "Normal",
            TextLook::default(),
            ParagraphLook::default(),
        )];
        let size = |half_points: u16| TextLook {
            half_points: Some(half_points),
            ..TextLook::default()
        };
        styles.push(own("Title", "Title", size(48), ParagraphLook::default()));
        for (level, half_points) in [36, 30, 26, 24, 24, 24].into_iter().enumerate() {
            let number = level + 1;
            styles.push(Style {
                next: Some("Normal".to_owned()),
                ..own(
                    &format!("Heading{number}"),
                    &format!("heading {number}"),
                    TextLook {
                        bold: Some(true),
                        ..size(half_points)
                    },
                    ParagraphLook {
                        before: Some(240),
                        after: Some(120),
                        keep_next: Some(true),
                        outline: Some(level as u8),
                        ..ParagraphLook::default()
                    },
                )
            });
        }
        let line = Edge {
            stroke: Stroke::Single,
            width: 18,
            color: Some([0xBF, 0xBF, 0xBF]),
            space: 8,
        };
        styles.push(own(
            "Quote",
            "Quote",
            TextLook {
                italic: Some(true),
                ..TextLook::default()
            },
            ParagraphLook {
                start: Some(360),
                edges: [None, None, None, Some(line)],
                ..ParagraphLook::default()
            },
        ));
        styles.push(own(
            "HTMLPreformatted",
            "HTML Preformatted",
            TextLook {
                font: Some("Courier New".to_owned()),
                ..size(20)
            },
            ParagraphLook {
                after: Some(0),
                leading: Some(Leading::Lines(240)),
                fill: Some([0xF2, 0xF2, 0xF2]),
                ..ParagraphLook::default()
            },
        ));
        Self {
            text: TextLook {
                font: Some("Calibri".to_owned()),
                ..size(24)
            },
            paragraph: ParagraphLook {
                after: Some(160),
                leading: Some(Leading::Lines(259)),
                ..ParagraphLook::default()
            },
            styles,
            sections: vec![Default::default()],
            ..Self::default()
        }
    }
}
