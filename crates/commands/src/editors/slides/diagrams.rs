//! Схемы SmartArt на слайде: узлы строками, вид и цвет.

use ro_i18n::Language;
use ro_slides::figures::{Diagram, DiagramKind, FigureChange};
use ro_slides::{Frame, Presentation, Shape, ShapeId, SlideId};

use super::address::{Spot, spot};
use super::objects::{Deck, added, free_name, step};
use crate::{Change, CommandError};

/// Схема по адресу. `None`, если там стоит что-то другое.
pub(super) fn find(
    deck: &Presentation,
    at: &str,
) -> Result<Option<(SlideId, ShapeId)>, CommandError> {
    Ok(match spot(deck, at)? {
        Spot::Shape(slide, shape) => deck.diagram(slide, shape).map(|_| (slide, shape)),
        _ => None,
    })
}

/// Вид схемы для читателя. У схемы из Office он неизвестен.
pub(super) fn kind(own: &Diagram) -> &'static str {
    own.kind().map_or("smartart", DiagramKind::name)
}

pub(super) fn add(
    scratch: &mut Deck,
    slide: SlideId,
    kind: DiagramKind,
    (frame, text): (Frame, &str),
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let mut own = Diagram::new(kind);
    if !text.is_empty() {
        let change = FigureChange {
            text: Some(text.to_owned()),
            ..FigureChange::default()
        };
        let next = own.changed(&change);
        own = next.map_err(|reason| CommandError::invalid(&reason))?;
    }
    let name = free_name(deck, slide, language.pick("Схема", "Diagram"));
    let edit = deck.add_shape(slide, Shape::new_diagram(&name, frame, own));
    added(scratch, edit)
}

pub(super) fn change(
    scratch: &mut Deck,
    (at, slide, shape): (&str, SlideId, ShapeId),
    change: &FigureChange,
) -> Result<Vec<Change>, CommandError> {
    let show = |deck: &Presentation| {
        let own = deck.diagram(slide, shape);
        own.map_or_else(String::new, |own| {
            format!("{}: {}", kind(own), own.outline())
        })
    };
    step(scratch, at, show, |deck| {
        deck.change_diagram(slide, shape, change)
    })
}
