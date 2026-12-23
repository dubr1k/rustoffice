//! Адреса в записанной копии.

use ro_documents::OpenDocument;
use ro_pdf::{AnnotationId, Page, Part, Rect};
use ro_writer::ParagraphId;

/// Номера абзацев и пометок раздаются при открытии файла, поэтому после
/// вставки или удаления в копии они другие. Возвращает новый адрес, если он
/// отличается. Строки и изображения страницы PDF нумеруются заново после её
/// правки. Адреса ячеек и фигур не меняются.
pub fn address_in_copy(edited: &OpenDocument, copy: &OpenDocument, at: &str) -> Option<String> {
    let moved = match (edited, copy) {
        (OpenDocument::Writer(edited), OpenDocument::Writer(copy)) => {
            let id = ParagraphId::parse(at)?;
            let index = edited.session.model().index_of(id).ok()?;
            let paragraph = copy.session.model().paragraphs().get(index)?;
            paragraph.id.to_string()
        }
        (OpenDocument::Pdf(edited), OpenDocument::Pdf(copy)) if at.contains('/') => {
            let (number, part) = at.split_once('/')?;
            let index = number.parse::<usize>().ok()?.checked_sub(1)?;
            let old = edited.session.model().pages.get(index)?;
            let new = copy.session.model().pages.get(index)?;
            let place = |text: &str| text.parse::<usize>().ok()?.checked_sub(1);
            let part = match part.strip_prefix('i') {
                Some(image) => Part::Image(place(image)?),
                None => Part::Line(place(part)?),
            };
            let found = nearest(old, new, part).filter(|_| old.has_content_edits())?;
            match part {
                Part::Line(_) => format!("{number}/{}", found + 1),
                Part::Image(_) => format!("{number}/i{}", found + 1),
            }
        }
        (OpenDocument::Pdf(edited), OpenDocument::Pdf(copy)) => {
            let id = AnnotationId(at.strip_prefix('a')?.parse().ok()?);
            let pages = edited.session.model().pages.iter();
            pages
                .zip(&copy.session.model().pages)
                .find_map(|(old, new)| {
                    let place = old.annotations.iter().position(|known| known.id == id)?;
                    Some(new.annotations.get(place)?.id.to_string())
                })?
        }
        _ => return None,
    };
    (moved != at).then_some(moved)
}

/// Та же строка или то же изображение: ближайшее к прежнему месту. Строка
/// могла слиться с соседней, поэтому её текст ищется внутри новой.
fn nearest(old: &Page, new: &Page, part: Part) -> Option<usize> {
    let from = old.part_rect(part)?;
    let far = |rect: &Rect| (rect.x - from.x).abs() + (rect.y - from.y).abs();
    let places: Vec<(usize, f32)> = match part {
        Part::Line(line) => {
            let text = old.text[line].text.trim();
            let lines = new.text.iter().enumerate();
            let known = lines.filter(|(_, line)| line.text.contains(text));
            known.map(|(at, line)| (at, far(&line.rect))).collect()
        }
        Part::Image(_) => {
            let images = new.shown_images();
            images.map(|(at, rect)| (at, far(rect))).collect()
        }
    };
    let nearest = places.into_iter().min_by(|a, b| a.1.total_cmp(&b.1));
    nearest.map(|(at, _)| at)
}
