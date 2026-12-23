//! Заметки докладчика.

use ro_codecs::Patch;
use ro_drawing::look::Context;
use ro_i18n::Language;
use ro_opc::ns;
use ro_slides::TextParagraph;

use super::deck::ORDER;
use super::links::LinkTable;
use super::parts::Parts;
use super::text;
use crate::read::links::Links;
use crate::read::related;
use crate::read::shapes::notes_bodies;
use crate::read::text::paragraphs;
use crate::{PptxError, blank};
use ro_drawing::children::Children;

/// Записывает текст заметок слайда. Без части заметок она создаётся.
pub(super) fn write(
    parts: &mut Parts<'_>,
    main: &str,
    slide: &str,
    notes: &str,
) -> Result<(), PptxError> {
    if let Some(part) = related(&parts.package, slide, "notesSlide")? {
        return rewrite(parts, &part, notes);
    }
    if notes.is_empty() {
        return Ok(());
    }
    let master = master(parts, main)?;
    let body = blank::notes_slide(&text::new_paragraphs(
        "a:",
        &TextParagraph::rewrite(&[], notes).unwrap_or_default(),
        &LinkTable::default(),
    ));
    let part = parts.add(
        "ppt/notesSlides/notesSlide",
        "presentationml.notesSlide",
        body,
    )?;
    parts.relate(&part, "notesMaster", &master)?;
    parts.relate(&part, "slide", slide)?;
    parts.relate(slide, "notesSlide", &part)?;
    Ok(())
}

fn rewrite(parts: &mut Parts<'_>, part: &str, notes: &str) -> Result<(), PptxError> {
    let tree = parts.package.xml(part)?;
    let context = Context::new(&tree, &|_| None);
    let bodies = notes_bodies(&tree);
    let Some((first, rest)) = bodies.split_first() else {
        return Err(PptxError::MissingMedia);
    };
    let mut patch = Patch::new();
    let origin = paragraphs(&context, *first, Links::NONE);
    let output = TextParagraph::rewrite(&origin, notes).map_err(|_| PptxError::MissingMedia)?;
    let links = LinkTable::default();
    text::write(&tree, *first, &origin, &output, &links, &mut patch);
    // Заметка из нескольких полей собирается в первом.
    for body in rest {
        let origin = paragraphs(&context, *body, Links::NONE);
        if origin.iter().all(TextParagraph::is_empty) {
            continue;
        }
        let empty = TextParagraph::rewrite(&origin, "").map_err(|_| PptxError::MissingMedia)?;
        text::write(&tree, *body, &origin, &empty, &links, &mut patch);
    }
    parts.package.patch(part, patch)?;
    Ok(())
}

/// Переносит заметки на копию слайда вместе с их оформлением.
pub(super) fn copy(
    parts: &mut Parts<'_>,
    main: &str,
    from: &str,
    to: &str,
    (before, notes): (&str, &str),
) -> Result<(), PptxError> {
    if let Some(known) = related(parts.origin, from, "notesSlide")? {
        let part = parts.copy_notes(&known)?;
        parts.relate(&part, "slide", to)?;
        parts.relate(to, "notesSlide", &part)?;
    }
    match before == notes {
        true => Ok(()),
        false => write(parts, main, to, notes),
    }
}

/// Образец заметок. Без него PowerPoint считает заметки повреждёнными.
fn master(parts: &mut Parts<'_>, main: &str) -> Result<String, PptxError> {
    if let Some(known) = related(&parts.package, main, "notesMaster")? {
        return Ok(known);
    }
    let theme = parts.add("ppt/theme/theme", "theme", blank::theme())?;
    let part = parts.add(
        "ppt/notesMasters/notesMaster",
        "presentationml.notesMaster",
        blank::notes_master(Language::English),
    )?;
    parts.relate(&part, "theme", &theme)?;
    let relation = parts.relate(main, "notesMaster", &part)?;
    let tree = parts.package.xml(main)?;
    let root = tree.root();
    let p = tree.prefix(root).to_owned();
    let r = tree
        .prefix_for(root, ns::REL)
        .unwrap_or_else(|| "r:".to_owned());
    let mut patch = Patch::new();
    let mut children = Children::new(&tree, root, ORDER);
    children.set(
        &["notesMasterIdLst"],
        format!(
            "<{p}notesMasterIdLst><{p}notesMasterId {r}id=\"{relation}\"/></{p}notesMasterIdLst>"
        ),
    );
    children.write(&mut patch);
    parts.package.patch(main, patch)?;
    Ok(part)
}
