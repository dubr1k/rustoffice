//! Презентация из слайдов готовых макетов.

use ro_commands::Edit;
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_slides::Shape;
use serde::Deserialize;
use serde_json::Value;

use crate::build::{apply, blank, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deck {
    theme: Option<String>,
    slides: Vec<Slide>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Slide {
    layout: String,
    /// Тексты заполнителей по порядку. Каждая строка — абзац.
    texts: Vec<String>,
    #[serde(default)]
    table: Option<Vec<Vec<Value>>>,
    #[serde(default)]
    notes: Option<String>,
}

pub(crate) fn build(
    content: &str,
    design: Option<crate::Design>,
    options: &OpenOptions,
) -> Result<OpenDocument, String> {
    let deck: Deck = parse(content)?;
    let mut document = blank(DocumentKind::Slides, options)?;
    let own = count(&document);
    for slide in deck.slides {
        add(&mut document, slide, options)?;
    }
    // Слайды пустой презентации стояли первыми.
    let spare = (0..own).map(|_| Edit::Delete {
        at: "#1".to_owned(),
    });
    let mut edits: Vec<Edit> = spare.collect();
    edits.push(Edit::SetTheme {
        at: "#1".to_owned(),
        theme: design
            .as_ref()
            .map(|d| d.theme.to_owned())
            .or(deck.theme)
            .ok_or("Slides · theme")?,
    });
    apply(&mut document, &edits, options)?;
    if let Some(design) = design {
        design.apply(&mut document, options)?;
    }
    Ok(document)
}

fn count(document: &OpenDocument) -> usize {
    match document {
        OpenDocument::Slides(opened) => opened.session.model().slides.len(),
        _ => 0,
    }
}

fn add(document: &mut OpenDocument, slide: Slide, options: &OpenOptions) -> Result<(), String> {
    let new = Edit::AddSlide {
        after: None,
        layout: Some(slide.layout),
        title: None,
        text: None,
    };
    apply(document, &[new], options)?;
    let at = format!("#{}", count(document));
    let OpenDocument::Slides(opened) = &*document else {
        return Ok(());
    };
    let shapes = opened.session.model().slides.last();
    let shapes = shapes.map_or(&[][..], |slide| &slide.shapes);
    let holders = shapes.iter().filter(|shape| Shape::is_empty_holder(shape));
    let mut edits: Vec<Edit> = holders
        .zip(slide.texts)
        .map(|(shape, text)| Edit::SetText {
            at: format!("{at}/{}", shape.id),
            text,
        })
        .collect();
    if let Some(values) = slide.table {
        edits.push(Edit::AddTable {
            at: at.clone(),
            values,
            rect: None,
        });
    }
    if let Some(text) = slide.notes {
        edits.push(Edit::SetNotes { at, text });
    }
    apply(document, &edits, options)?;
    Ok(())
}
