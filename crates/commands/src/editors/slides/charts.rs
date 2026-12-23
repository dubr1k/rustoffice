//! Диаграммы слайдов.

use ro_i18n::{Language, Phrase};
use ro_slides::{Presentation, Shape};

use super::super::chart_data::{self, Look};
use super::address::{shape, slide};
use super::objects::{Deck, added, free_name, step};
use super::points;
use crate::chart::ChartFields;
use crate::editors::look;
use crate::{Change, CommandError};

/// Кегль надписей диаграммы на слайде в сотых долях пункта.
const SIZE: u32 = 1400;

pub(super) fn insert(
    scratch: &mut Deck,
    fields: &ChartFields,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    chart_data::check_slide(fields)?;
    let deck = scratch.model();
    let id = slide(deck, &fields.at)?;
    let page = deck.slide(id);
    let page = page.map_err(|_| CommandError::unknown_address(&fields.at))?;
    let theme = deck.theme(page);
    let look = Look {
        theme: &theme,
        size: SIZE,
    };
    let made = chart_data::create(fields, &look, language)?;
    let frame = match fields.rect {
        Some(rect) => look::frame(rect),
        None => deck.middle(deck.width * 8 / 10, deck.height * 6 / 10),
    };
    let name = free_name(deck, id, language.pick("Диаграмма", "Chart"));
    let edit = deck.add_shape(id, Shape::new_chart(&name, frame, made));
    let mut changes = added(scratch, edit)?;
    if let Some(change) = changes.first_mut() {
        change.after = summary(scratch.model(), &change.at);
    }
    Ok(changes)
}

pub(super) fn change(
    scratch: &mut Deck,
    fields: &ChartFields,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    chart_data::check_slide(fields)?;
    if fields.rect.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "место диаграммы меняет set_frame",
            "use set_frame to move the chart",
        )));
    }
    let deck = scratch.model();
    let (page, id) = shape(deck, &fields.at)?;
    let known = deck.chart(page, id).ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "это не диаграмма, либо её данные связаны с другим файлом",
            "this is not a chart, or its data is linked to another file",
        ))
    })?;
    let own = deck.slide(page);
    let own = own.map_err(|_| CommandError::unknown_address(&fields.at))?;
    let made = chart_data::change((known.0, known.1), fields, &deck.theme(own), language)?;
    let show = |deck: &Presentation| summary(deck, &fields.at);
    step(scratch, &fields.at, show, |deck| {
        deck.set_chart(page, id, made)
    })
}

fn summary(deck: &Presentation, at: &str) -> String {
    let found = shape(deck, at).ok();
    let own = found.and_then(|(slide, shape)| deck.shape(slide, shape).ok());
    let Some(own) = own else {
        return String::new();
    };
    let chart = own.chart.as_ref().map(chart_data::summary);
    let place = [own.frame.x, own.frame.y, own.frame.width, own.frame.height];
    let place = place.map(|side| points(side).to_string()).join(", ");
    format!("{} ({place})", chart.unwrap_or_default())
}
