//! Секции презентации. Адрес — `section2` по порядку или GUID из ответа.

use ro_i18n::Language;
use ro_slides::{Presentation, Section};

use super::address::slide;
use super::objects::{Deck, step};
use crate::{Change, CommandError, Edit, Item};

pub(super) fn find(deck: &Presentation, at: &str) -> Option<usize> {
    if at.starts_with('{') {
        let mut known = deck.sections.iter();
        return known.position(|section| section.id.eq_ignore_ascii_case(at));
    }
    let index = at.strip_prefix("section")?.parse::<usize>().ok()?;
    index
        .checked_sub(1)
        .filter(|index| *index < deck.sections.len())
}

pub(super) fn section(deck: &Presentation, at: &str) -> Result<usize, CommandError> {
    find(deck, at).ok_or_else(|| CommandError::unknown_address(at))
}

pub(super) fn describe(deck: &Presentation, index: usize) -> Item {
    let Section {
        id, name, count, ..
    } = &deck.sections[index];
    let first = deck.section_range(index).unwrap_or_default().start;
    let first = deck.slides.get(first).filter(|_| *count > 0);
    Item::new(id.clone(), "section", name.clone())
        .with("number", index + 1)
        .with("slides", *count)
        .maybe("first", first.map(|slide| slide.id.to_string()))
}

/// Идентификатор секции слайда для ответа о слайде.
pub(super) fn of_slide(deck: &Presentation, slide: usize) -> Option<String> {
    let index = deck.section_of(slide)?;
    Some(deck.sections[index].id.clone())
}

/// `None` — операция не о секциях.
pub(super) fn edit(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Option<Vec<Change>>, CommandError> {
    let deck = scratch.model();
    let changes = match edit {
        Edit::AddSection { at, name } => {
            let first = slide(deck, at)?;
            let rest = language.pick("Секция по умолчанию", "Default Section");
            let show = |_: &Presentation| String::new();
            let mut changes = step(scratch, at, show, |deck| {
                deck.add_section(first, name, rest)
            })?;
            let deck = scratch.model();
            let at = deck.index_of(first).ok().and_then(|at| deck.section_of(at));
            if let Some(section) = at.map(|at| &deck.sections[at]) {
                changes[0].at.clone_from(&section.id);
                changes[0].after.clone_from(&section.name);
            }
            changes
        }
        Edit::RenameSection { at, name } => {
            let index = section(deck, at)?;
            let show = |deck: &Presentation| deck.sections[index].name.clone();
            step(scratch, at, show, |deck| deck.rename_section(index, name))?
        }
        Edit::MoveSection { at, to } => {
            let index = section(deck, at)?;
            let to = super::objects::place(*to, deck.sections.len())?;
            let id = deck.sections[index].id.clone();
            let show = |deck: &Presentation| {
                let at = find(deck, &id).unwrap_or(0) + 1;
                at.to_string()
            };
            step(scratch, at, show, |deck| deck.move_section(index, to))?
        }
        Edit::DeleteSection { at } => {
            let index = section(deck, at)?;
            let name = deck.sections[index].name.clone();
            let show = |_: &Presentation| String::new();
            let mut changes = step(scratch, at, show, |deck| deck.remove_section(index))?;
            changes[0].before = name;
            language
                .pick(
                    "секция удалена, слайды остались",
                    "section deleted, slides kept",
                )
                .clone_into(&mut changes[0].after);
            changes
        }
        _ => return Ok(None),
    };
    Ok(Some(changes))
}
