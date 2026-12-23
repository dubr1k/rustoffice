//! Слайды презентации: по одному на страницу или раздаточные материалы.

use egui::{Pos2, Rect};
use ro_documents::OpenDocument;
use ro_paper::{Heading, Link, Spot, Target};
use ro_slides::{Link as SlideLink, Presentation, SlideId};
use ro_slides_view::SlidePages;

use super::{Sewn, Shop, address, area};
use crate::{ExportError, Layout, Source};

pub(super) fn sew(shop: &mut Shop<'_>, source: Source) -> Result<Sewn, ExportError> {
    let OpenDocument::Slides(opened) = source.document else {
        return Ok(Sewn::default());
    };
    let deck = opened.session.model();
    let mut chosen = shop.chosen(deck.slides.len())?;
    if shop.order.pages.is_none() {
        // Скрытый слайд попадает в файл, только если его назвали сами.
        chosen.retain(|slide| !deck.slides[*slide].hidden);
        if chosen.is_empty() {
            return Err(ExportError::Empty);
        }
    }
    let resource = |name: &str| opened.file.resource(name);
    if shop.order.layout != Layout::Slides {
        return super::handout::sew(shop, deck, &resource, &chosen);
    }
    let mut pages = SlidePages::default();
    let mut sewn = Sewn::default();
    for (index, number) in chosen.iter().enumerate() {
        shop.step(index, chosen.len())?;
        let slide = &deck.slides[*number];
        let kit = &mut shop.kit;
        let mut leaf = shop.press.leaf(SlidePages::size(deck), |ui| {
            pages.draw(ui, kit, (deck, slide), (Pos2::ZERO, 1.0), &resource);
        })?;
        leaf.links = links(
            deck,
            *number,
            |rect| rect,
            |slide| {
                let leaf = chosen.binary_search(&slide).ok()?;
                Some(Spot { leaf, top: 0.0 })
            },
        );
        sewn.leaves.push(leaf);
        sewn.outline.push(Heading {
            level: 0,
            text: slide.title(),
            spot: Spot {
                leaf: index,
                top: 0.0,
            },
        });
    }
    sewn.numbers = chosen;
    Ok(sewn)
}

/// Переходы со слайда `number`. `place` переводит его место на лист, `spot`
/// находит слайд в файле.
pub(super) fn links(
    deck: &Presentation,
    number: usize,
    place: impl Fn(Rect) -> Rect,
    spot: impl Fn(usize) -> Option<Spot>,
) -> Vec<Link> {
    let links = SlidePages::links(&deck.slides[number]).into_iter();
    links
        .filter_map(|(rect, link)| match link {
            SlideLink::Address(target) => address(place(rect), &target),
            link => {
                let spot = spot(landing(deck, &link, number)?)?;
                Some(Link {
                    area: area(place(rect)),
                    target: Target::Spot(spot),
                })
            }
        })
        .collect()
}

/// Слайд, к которому ведёт переход со слайда `from`.
fn landing(deck: &Presentation, link: &SlideLink, from: usize) -> Option<usize> {
    let place = |id: SlideId| deck.slides.iter().position(|slide| slide.id == id);
    match link {
        SlideLink::Slide(id) => place(*id),
        SlideLink::Next => Some(from + 1),
        SlideLink::Previous => from.checked_sub(1),
        SlideLink::First => Some(0),
        SlideLink::Last => deck.slides.len().checked_sub(1),
        SlideLink::Show(id, _) => {
            let show = deck.custom_show(*id)?;
            place(*show.slides.first()?)
        }
        SlideLink::Address(_) | SlideLink::End | SlideLink::Blocked => None,
    }
}
