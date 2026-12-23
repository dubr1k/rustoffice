//! Адреса всей группы разбираются по одной исходной версии презентации.

use std::collections::BTreeSet;

use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase};
use ro_slides::{Clip, Presentation};

use super::address::slide;
use super::objects::{Deck, place};
use super::sections::section;
use crate::{Change, CommandError, Edit, ErrorCode};

fn position(deck: &Presentation, at: usize) -> String {
    let n = at + 1;
    match deck.section_of(at) {
        Some(i) => format!("{n} ({})", deck.sections[i].name),
        None => n.to_string(),
    }
}

pub(super) fn transfer(
    scratch: &mut Deck,
    addresses: &[String],
    gap: usize,
    copy: bool,
    target: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let group = resolve(deck, addresses)?;
    let slot = place(gap, deck.slides.len() + 1)?;
    let target = target.map(|at| section(deck, at)).transpose()?;
    let edit = deck
        .transfer_slides(&group, slot, target, copy)
        .map_err(|error| CommandError::invalid(&error))?;
    let before: Vec<_> = group
        .iter()
        .map(|&at| {
            if copy {
                deck.slides[at].id.to_string()
            } else {
                position(deck, at)
            }
        })
        .collect();
    scratch.commit(edit)?;
    let deck = scratch.model();
    let first = scratch
        .selection
        .as_ref()
        .and_then(|s| deck.index_of(s.slide).ok())
        .ok_or_else(|| CommandError::unknown_address(&addresses[0]))?;
    Ok(before
        .into_iter()
        .enumerate()
        .map(|(offset, before)| {
            let at = first + offset;
            Change {
                at: deck.slides[at].id.to_string(),
                before,
                after: position(deck, at),
                ..Change::default()
            }
        })
        .collect())
}

fn resolve(deck: &Presentation, addresses: &[String]) -> Result<BTreeSet<usize>, CommandError> {
    let mut group = BTreeSet::new();
    for at in addresses {
        let id = slide(deck, at)?;
        let index = deck
            .index_of(id)
            .map_err(|error| CommandError::invalid(&error))?;
        group.insert(index);
    }
    if group.is_empty() || group.len() != addresses.len() {
        return Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
            language
                .pick(
                    "Выберите хотя бы один слайд без повторов.",
                    "Choose one or more distinct slides.",
                )
                .to_owned()
        }));
    }
    Ok(group)
}

impl Edit {
    /// Выбирает только запрошенные слайды в уже разрешённом и открытом документе.
    pub fn attach_slides(&mut self, document: &OpenDocument) -> Result<(), CommandError> {
        let missing = Phrase::new(
            "Нужна исходная презентация.",
            "A source presentation is required.",
        );
        let (Self::ImportSlides { slides, clip, .. }, OpenDocument::Slides(opened)) =
            (self, document)
        else {
            return Err(CommandError::invalid(&missing));
        };
        let deck = opened.session.model();
        let indices = resolve(deck, slides)?;
        let file = |name: &str| opened.file.resource(name).map(<[u8]>::to_vec);
        *clip = Some(Box::new(
            deck.clip_slides(indices, &file)
                .ok_or_else(|| CommandError::invalid(&missing))?,
        ));
        Ok(())
    }
}

pub(super) fn import(
    scratch: &mut Deck,
    clip: Option<&Clip>,
    after: Option<&str>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let clip = clip.ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "Исходная презентация не прочитана.",
            "The source presentation has not been read.",
        ))
    })?;
    let after = after.map(|at| slide(deck, at)).transpose()?;
    let count = deck.slides.len();
    let start = match after {
        Some(id) => {
            deck.index_of(id)
                .map_err(|error| CommandError::invalid(&error))?
                + 1
        }
        None => count,
    };
    let default = language.pick("Секция по умолчанию", "Default Section");
    let edit = deck
        .paste_with_default(after, clip, false, default)
        .map_err(|error| CommandError::invalid(&error))?;
    scratch.commit(edit)?;
    let deck = scratch.model();
    Ok((start..start + (deck.slides.len() - count))
        .map(|at| Change {
            at: deck.slides[at].id.to_string(),
            after: position(deck, at),
            ..Change::default()
        })
        .collect())
}
