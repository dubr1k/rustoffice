//! Пометки агента: по области, пером и смена вида.

use ro_pdf::{Annotation, AnnotationKind, Caption, Document, Ink, MarkStyle, Picture, Point, Rect};

use super::{annotation, contents, page_index, rect};
use crate::edit::AnnotationShape;
use crate::editors::message;
use crate::formatting::parse_color;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

/// Цвет и толщина пера, если агент их не назвал.
const PEN: ([u8; 3], f32) = ([31, 95, 196], 1.5);

pub(super) fn kind(shape: AnnotationShape) -> AnnotationKind {
    match shape {
        AnnotationShape::Highlight => AnnotationKind::Highlight,
        AnnotationShape::Rectangle => AnnotationKind::Rectangle,
        AnnotationShape::Note => AnnotationKind::Note,
        AnnotationShape::Underline => AnnotationKind::Underline,
        AnnotationShape::Strikeout => AnnotationKind::Strikeout,
        AnnotationShape::Text => AnnotationKind::TextBox,
        AnnotationShape::Redaction => AnnotationKind::Redaction,
    }
}

fn style(color: Option<&str>, size: Option<f32>) -> Result<MarkStyle, CommandError> {
    let color = color.map(parse_color).transpose()?;
    Ok(MarkStyle { color, size })
}

/// Новая пометка страницы: её адрес и настоящая область.
fn added(document: &Document, page: usize, text: &str) -> Vec<Change> {
    let known = document.pages[page].annotations.last();
    vec![Change {
        at: known.map(|known| known.id.to_string()).unwrap_or_default(),
        after: text.to_owned(),
        rect: known.map(|known| super::sides(&known.rect)),
        ..Change::default()
    }]
}

pub(super) fn annotate(
    scratch: &mut Scratch<Document>,
    page: usize,
    (shape, sides): (AnnotationShape, [f32; 4]),
    caption: Caption<'_>,
    (color, size): (Option<&str>, Option<f32>),
) -> Result<Vec<Change>, CommandError> {
    let index = page_index(scratch.model(), page)?;
    let style = style(color, size)?;
    let model = scratch.model();
    let edit = model.annotate_as(index, kind(shape), rect(sides), caption, style);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(added(scratch.model(), index, caption.contents))
}

pub(super) fn draw(
    scratch: &mut Scratch<Document>,
    page: usize,
    strokes: &[Vec<[f32; 2]>],
    (color, width, opacity): (Option<&str>, Option<f32>, Option<u8>),
    caption: Caption<'_>,
) -> Result<Vec<Change>, CommandError> {
    let index = page_index(scratch.model(), page)?;
    let color = style(color, None)?.color.unwrap_or(PEN.0);
    let point = |[x, y]: &[f32; 2]| Point { x: *x, y: *y };
    let strokes = strokes.iter().filter(|stroke| !stroke.is_empty());
    let ink = Ink {
        strokes: strokes
            .map(|stroke| stroke.iter().map(point).collect())
            .collect(),
        width: width.unwrap_or(PEN.1),
        opacity: opacity.unwrap_or(100),
    };
    let edit = scratch.model().draw(index, ink, color, caption);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(added(scratch.model(), index, caption.contents))
}

/// Меняет вид, место и изображение пометки одной операцией.
pub(super) fn change(
    scratch: &mut Scratch<Document>,
    at: &str,
    (color, size): (Option<&str>, Option<f32>),
    area: Option<Rect>,
    picture: Option<Picture>,
) -> Result<Vec<Change>, CommandError> {
    let (page, id) = annotation(scratch.model(), at)?;
    let find = |document: &Document| {
        let mut known = document.pages[page].annotations.iter();
        known.find(|known| known.id == id).cloned()
    };
    let unknown = || CommandError::unknown_address(at);
    let old = find(scratch.model()).ok_or_else(unknown)?;
    let is_replaced = picture.is_some();
    if color.is_some() || size.is_some() || (area.is_none() && !is_replaced) {
        let edit = scratch.model().restyle(page, id, style(color, size)?);
        scratch.commit(edit.map_err(|e| message(&e))?)?;
    }
    if let Some(picture) = picture {
        let edit = scratch.model().replace_picture(page, id, picture, area);
        scratch.commit(edit.map_err(|e| message(&e))?)?;
    } else if let Some(area) = area {
        // Растянутое изображение агент не увидит, поэтому пропорции остаются.
        let is_picture = old.kind == AnnotationKind::Stamp;
        let (width, height) = (old.rect.width, old.rect.height);
        let rect = match is_picture && width > 0.0 && height > 0.0 {
            true => area.fitted(width, height),
            false => area,
        };
        let edit = scratch.model().place_annotation(page, id, rect);
        scratch.commit(edit.map_err(|e| message(&e))?)?;
    }
    let new = find(scratch.model()).ok_or_else(unknown)?;
    let is_moved = is_replaced || area.is_some();
    Ok(vec![Change {
        at: at.to_owned(),
        before: summary(&old, is_moved),
        after: summary(&new, is_moved),
        rect: is_moved.then(|| super::sides(&new.rect)),
        ..Change::default()
    }])
}

/// Вид пометки для списка изменений.
fn summary(annotation: &Annotation, is_moved: bool) -> String {
    let place = match is_moved {
        true => format!(", {:?}", super::sides(&annotation.rect)),
        false => String::new(),
    };
    if annotation.kind == AnnotationKind::Stamp {
        return format!("image{place}");
    }
    let [r, g, b] = annotation.color;
    let color = format!("#{r:02X}{g:02X}{b:02X}");
    match &annotation.body {
        ro_pdf::Body::Text(text) => format!("{color}, {} pt{place}", text.size),
        _ => format!("{color}{place}"),
    }
}

pub(super) fn set_text(
    scratch: &mut Scratch<Document>,
    at: &str,
    text: &str,
) -> Result<Vec<Change>, CommandError> {
    let (page, id) = annotation(scratch.model(), at)?;
    let before = contents(scratch.model(), page, id);
    let edit = scratch.model().set_contents(page, id, text);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: contents(scratch.model(), page, id),
        ..Change::default()
    }])
}
