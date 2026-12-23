//! Встроенные стили заголовков, оглавления, указателя и подписей. Их добавляет первая же строка,
//! которой они нужны.

use crate::{
    Alignment, Document, Operation, ParagraphFormat, Style, StyleKind, StyleLook, TextFormat,
};

/// Отступ строки следующего уровня.
const STEP: i32 = 220;

/// Стиль документа с этим встроенным именем. Если его нет, правка добавит
/// новый.
pub(crate) fn built_in(document: &Document, name: &str, steps: &mut Vec<Operation>) -> String {
    let is_same =
        |style: &Style| style.kind == StyleKind::Paragraph && style.name.to_lowercase() == name;
    let planned = steps.iter().filter_map(|step| match step {
        Operation::PutStyle { style, .. } => style.as_deref(),
        _ => None,
    });
    let mut all = document.styles.iter().chain(planned);
    if let Some(style) = all.find(|style| is_same(style)) {
        return style.id.clone();
    }
    let planned = steps.iter();
    let planned = planned.filter(|step| matches!(step, Operation::PutStyle { .. }));
    let index = document.styles.len() + planned.count();
    let style = Style {
        id: free_id(document, name),
        name: name.to_owned(),
        own: look(document, name),
        parent: document.default_style.clone(),
        next: document.default_style.clone(),
        is_new: true,
        ..Style::default()
    };
    let id = style.id.clone();
    steps.push(Operation::PutStyle {
        index,
        id: id.clone(),
        style: Some(Box::new(style)),
    });
    id
}

/// Идентификатор, как у Word: `TOC1`, `TableofFigures`.
fn free_id(document: &Document, name: &str) -> String {
    let capital = |word: &str| {
        let mut symbols = word.chars();
        let first = symbols.next().map(|symbol| symbol.to_ascii_uppercase());
        first.into_iter().chain(symbols).collect::<String>()
    };
    let base: String = match name.strip_prefix("toc ") {
        Some(rest) => format!("TOC{}", capital(rest)),
        None => name.split(' ').map(capital).collect(),
    };
    let is_taken = |id: &String| {
        document.style(id).is_some() || document.reserved_styles.iter().any(|(own, _)| own == id)
    };
    let mut ids = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}_{n}")));
    ids.find(|id| !is_taken(id)).unwrap_or(base)
}

fn look(document: &Document, name: &str) -> StyleLook {
    let (kind, level) = name.rsplit_once(' ').unwrap_or((name, ""));
    let level: i32 = level.parse().unwrap_or(1);
    let indent = Some((level - 1) * STEP).filter(|indent| *indent > 0);
    let line = |space_after, indent_start| ParagraphFormat {
        space_before: Some(0),
        space_after: Some(space_after),
        indent_start,
        ..ParagraphFormat::default()
    };
    match (name, kind) {
        // Заголовок самого оглавления похож на главу, но в него не попадает.
        ("toc heading", _) => {
            let chapter = document.heading_style(1);
            StyleLook {
                text: chapter.map(|style| style.text.clone()).unwrap_or_default(),
                paragraph: chapter
                    .map(|style| style.paragraph.clone())
                    .unwrap_or_default(),
                ..StyleLook::default()
            }
        }
        (_, "heading") => crate::style::heading_look(level.clamp(1, 9) as u8),
        // Вторая и следующие строки записи отступают.
        ("bibliography", _) => StyleLook {
            paragraph: ParagraphFormat {
                indent_start: Some(360),
                indent_first: Some(-360),
                ..ParagraphFormat::default()
            },
            ..StyleLook::default()
        },
        ("caption", _) => StyleLook {
            text: TextFormat {
                italic: Some(true),
                ..TextFormat::default()
            },
            paragraph: ParagraphFormat {
                space_after: Some(200),
                alignment: Some(Alignment::Start),
                ..ParagraphFormat::default()
            },
            ..StyleLook::default()
        },
        ("index heading", _) => StyleLook {
            text: TextFormat {
                bold: Some(true),
                ..TextFormat::default()
            },
            paragraph: ParagraphFormat {
                space_before: Some(120),
                keep_with_next: Some(true),
                ..line(40, None)
            },
            ..StyleLook::default()
        },
        (_, "toc") => StyleLook {
            paragraph: line(100, indent),
            ..StyleLook::default()
        },
        _ => StyleLook {
            paragraph: line(0, indent),
            ..StyleLook::default()
        },
    }
}
