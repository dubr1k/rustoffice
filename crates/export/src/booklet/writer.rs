//! Страницы Writer.

use ro_documents::OpenDocument;
use ro_paper::{Heading, Link, Spot, Target};
use ro_writer_view::WriterPages;

use super::{Sewn, Shop, address, area};
use crate::{ExportError, Source};

/// Пока страницы не посчитаны, их размер неизвестен.
pub(crate) const ROUGH: (f32, f32) = (600.0, 850.0);

pub(super) fn sew(shop: &mut Shop<'_>, source: Source) -> Result<Sewn, ExportError> {
    let OpenDocument::Writer(opened) = source.document else {
        return Ok(Sewn::default());
    };
    let model = opened.session.model();
    let resolved = match shop.order.review.accepts() {
        Some(accept) if model.has_revisions() => {
            let resolved = model.without_revisions(accept);
            Some(resolved.map_err(ExportError::Writer)?)
        }
        _ => None,
    };
    let mut pages = WriterPages::new(resolved.as_ref().unwrap_or(model));
    let kit = &mut shop.kit;
    shop.press.prepare(ROUGH, |ui| pages.arrange(ui, kit))?;
    let resource = |name: &str| opened.file.resource(name);
    let chosen = shop.chosen(pages.count())?;
    let marks = pages.marks();
    let mut sewn = Sewn::default();
    for (index, page) in chosen.iter().enumerate() {
        shop.step(index, chosen.len())?;
        let size = pages.size(*page);
        let kit = &mut shop.kit;
        let mut leaf = shop
            .press
            .leaf(size, |ui| pages.draw(ui, kit, *page, &resource))?;
        let links = pages.links(*page).into_iter();
        leaf.links = links
            .filter_map(|(rect, target)| match target.strip_prefix('#') {
                Some(name) => {
                    let (page, top) = marks.get(&name.to_lowercase())?;
                    let leaf = chosen.binary_search(page).ok()?;
                    let spot = Spot { leaf, top: *top };
                    Some(Link {
                        area: area(rect),
                        target: Target::Spot(spot),
                    })
                }
                None => address(rect, &target),
            })
            .collect();
        sewn.leaves.push(leaf);
    }
    sewn.outline = pages
        .headings()
        .into_iter()
        .filter_map(|heading| {
            let leaf = chosen.binary_search(&heading.page).ok()?;
            Some(Heading {
                level: usize::from(heading.level.saturating_sub(1)),
                text: heading.text,
                spot: Spot {
                    leaf,
                    top: heading.top,
                },
            })
        })
        .collect();
    sewn.numbers = chosen;
    Ok(sewn)
}
