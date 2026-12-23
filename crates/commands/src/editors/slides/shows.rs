//! Произвольные показы и настройка показа. Адрес показа — `show0`, где число —
//! его номер в файле.

use ro_i18n::{Language, Phrase};
use ro_slides::{Presentation, ShowOptions, SlideId};
use serde_json::{Value, json};

use super::super::message;
use super::address::slide;
use super::objects::{Deck, step};
use crate::{Change, CommandError, Edit, Item};

/// Вся презентация вместо произвольного показа.
const ALL: &str = "all";

pub(super) fn find(deck: &Presentation, at: &str) -> Option<u32> {
    let id = at.strip_prefix("show")?.parse().ok()?;
    deck.custom_show(id).map(|show| show.id)
}

fn show(deck: &Presentation, at: &str) -> Result<u32, CommandError> {
    find(deck, at).ok_or_else(|| CommandError::unknown_address(at))
}

pub(super) fn describe(deck: &Presentation, id: u32) -> Option<Item> {
    let show = deck.custom_show(id)?;
    let slides: Vec<String> = show.slides.iter().map(SlideId::to_string).collect();
    Some(Item::new(format!("show{id}"), "custom_show", show.name.clone()).with("slides", slides))
}

/// Настройка, если она отличается от обычной.
pub(super) fn settings(deck: &Presentation) -> Option<Value> {
    let own = deck.show_options;
    (own != ShowOptions::default()).then(|| {
        json!({
            "loop": own.loops,
            "use_timings": own.uses_timings,
            "play_voice": own.plays_voice,
            "show": chosen(deck),
        })
    })
}

/// Что показывается: произвольный показ или вся презентация.
fn chosen(deck: &Presentation) -> String {
    let own = deck.show_options.custom;
    let own = own.filter(|id| deck.custom_show(*id).is_some());
    own.map_or(ALL.to_owned(), |id| format!("show{id}"))
}

fn slides(deck: &Presentation, all: &[String]) -> Result<Vec<SlideId>, CommandError> {
    let all = all.iter().map(|at| match slide(deck, at)? {
        page if page.is_page() => Err(CommandError::unknown_address(at)),
        id => Ok(id),
    });
    all.collect()
}

fn text(deck: &Presentation, id: u32) -> String {
    let Some(show) = deck.custom_show(id) else {
        return String::new();
    };
    let slides: Vec<String> = show.slides.iter().map(SlideId::to_string).collect();
    format!("{}: {}", show.name, slides.join(", "))
}

/// `None` — операция не о показах.
pub(super) fn edit(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Option<Vec<Change>>, CommandError> {
    let deck = scratch.model();
    let changes = match edit {
        Edit::AddCustomShow {
            name,
            slides: wanted,
        } => {
            let wanted = slides(deck, wanted)?;
            let added = deck.add_custom_show(name, &wanted);
            let (id, added) = added.map_err(|error| message(&error))?;
            scratch.commit(added)?;
            vec![Change {
                at: format!("show{id}"),
                after: text(scratch.model(), id),
                ..Change::default()
            }]
        }
        Edit::ChangeCustomShow {
            at,
            name,
            slides: wanted,
        } => {
            if name.is_none() && wanted.is_none() {
                return Err(CommandError::invalid(&Phrase::new(
                    "укажите новое название или слайды показа",
                    "give a new name or the slides of the show",
                )));
            }
            let id = show(deck, at)?;
            let wanted = wanted.as_deref().map(|all| slides(deck, all));
            let wanted = wanted.transpose()?;
            let shown = |deck: &Presentation| text(deck, id);
            step(scratch, at, shown, |deck| {
                deck.change_custom_show(id, name.as_deref(), wanted.as_deref())
            })?
        }
        Edit::DeleteCustomShow { at } => {
            let id = show(deck, at)?;
            let shown = |deck: &Presentation| text(deck, id);
            step(scratch, at, shown, |deck| deck.remove_custom_show(id))?
        }
        Edit::SetShowOptions {
            loops,
            use_timings,
            play_voice,
            show: wanted,
        } => {
            let mut options = deck.show_options;
            options.loops = loops.unwrap_or(options.loops);
            options.uses_timings = use_timings.unwrap_or(options.uses_timings);
            options.plays_voice = play_voice.unwrap_or(options.plays_voice);
            match wanted.as_deref() {
                None => {}
                Some(ALL) => options.custom = None,
                Some(at) => options.custom = Some(show(deck, at)?),
            }
            let shown = |deck: &Presentation| {
                let own = deck.show_options;
                let pick = |is_on: bool| match is_on {
                    true => language.pick("да", "yes"),
                    false => language.pick("нет", "no"),
                };
                let loops = language.pick("по кругу", "loop");
                let timings = language.pick("по времени", "timings");
                let (on, timed) = (pick(own.loops), pick(own.uses_timings));
                let voice = language.pick("голос", "voice");
                let heard = pick(own.plays_voice);
                format!(
                    "{}, {loops}: {on}, {timings}: {timed}, {voice}: {heard}",
                    chosen(deck)
                )
            };
            step(scratch, "show", shown, |deck| {
                deck.set_show_options(options)
            })?
        }
        _ => return Ok(None),
    };
    Ok(Some(changes))
}
