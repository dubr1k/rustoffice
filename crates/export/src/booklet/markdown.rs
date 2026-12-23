//! Заметка Markdown: сначала одна лента, затем листы A4.

use ro_documents::OpenDocument;
use ro_markdown_view::{MarkdownPages, MarkdownTape, PictureFolder};
use ro_paper::{Frame, Heading};

use super::{Sewn, Shop, address};
use crate::{ExportError, Source};

/// A4 с полями в два сантиметра.
const FRAME: Frame = Frame {
    width: 595.3,
    height: 841.9,
    left: 56.7,
    top: 56.7,
    bottom: 56.7,
};

pub(super) fn sew(shop: &mut Shop<'_>, source: Source) -> Result<Sewn, ExportError> {
    let OpenDocument::Markdown(opened) = &source.document else {
        return Ok(Sewn::default());
    };
    let folder = source.path.as_deref().map(|document| PictureFolder {
        document,
        read: &source.read,
    });
    let width = FRAME.width - 2.0 * FRAME.left;
    let mut pages = MarkdownPages::default();
    let mut tape = MarkdownTape::default();
    let kit = &mut shop.kit;
    // Высота ленты нужна до рисования: за краем окна ничего не рисуется.
    shop.press.prepare((width, FRAME.height), |ui| {
        tape = pages.draw(ui, kit, &opened.session, width, folder);
    })?;
    shop.cancel.check()?;
    let size = (width, tape.height.max(1.0));
    let mut leaf = shop.press.leaf(size, |ui| {
        tape = pages.draw(ui, kit, &opened.session, width, folder);
    })?;
    let links = tape.links.iter();
    leaf.links = links
        .filter_map(|(rect, target)| address(*rect, target))
        .collect();
    let parts = leaf.split(FRAME, &tape.keep);
    let chosen = shop.chosen(parts.leaves.len())?;
    let headings = tape.headings.iter().filter_map(|(level, text, y)| {
        let mut spot = parts.spot(*y);
        spot.leaf = chosen.binary_search(&spot.leaf).ok()?;
        Some(Heading {
            level: usize::from(level.saturating_sub(1)),
            text: text.clone(),
            spot,
        })
    });
    let outline = headings.collect();
    let leaves = parts.leaves.into_iter().enumerate();
    let leaves = leaves.filter(|(index, _)| chosen.binary_search(index).is_ok());
    let leaves = leaves.map(|(_, leaf)| leaf).collect();
    Ok(Sewn {
        leaves,
        outline,
        numbers: chosen,
    })
}
