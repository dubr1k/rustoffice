//! Эффекты и объём фигуры: тень, свечение, отражение, края, скос и камера.

use ro_i18n::{Language, Phrase};

use super::address::{Spot, spot};
use super::objects::{Deck, step};
use crate::editors::look::{effects, effects_value};
use crate::{Change, CommandError, ShapeEffects};

pub(super) fn apply(
    scratch: &mut Deck,
    wanted: &ShapeEffects,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let at = &wanted.at;
    let Spot::Shape(slide, shape) = spot(scratch.model(), at)? else {
        return Err(CommandError::invalid(&Phrase::new(
            "эффекты меняются только у фигуры",
            "only a shape can have effects",
        )));
    };
    let changes = effects(wanted)?;
    let show = |deck: &ro_slides::Presentation| {
        let known = deck.shape(slide, shape).ok();
        match known.and_then(|own| effects_value(&own.look)) {
            Some(value) => value.to_string(),
            None => language.pick("без эффектов", "no effects").to_owned(),
        }
    };
    step(scratch, at, show, |deck| {
        deck.set_look(slide, shape, |look| {
            for change in &changes {
                look.change(change);
            }
        })
    })
}
