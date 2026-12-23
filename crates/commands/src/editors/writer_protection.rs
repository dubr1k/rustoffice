//! Ограничение правки DOCX.

use ro_i18n::Language;
use ro_writer::{Document, Owner, ProtectionMode};

use super::message;
use crate::edit::Restriction;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Item};

fn mode(restriction: Restriction) -> ProtectionMode {
    match restriction {
        Restriction::ReadOnly => ProtectionMode::ReadOnly,
        Restriction::Comments => ProtectionMode::Comments,
        Restriction::TrackedChanges => ProtectionMode::TrackedChanges,
        Restriction::Forms => ProtectionMode::Forms,
    }
}

fn show(document: &Document, language: Language) -> String {
    let known = document.protection.as_ref();
    known.map_or_else(String::new, |known| {
        known.mode.label().get(language).to_owned()
    })
}

/// Действующее ограничение для обзора документа.
pub(super) fn describe(document: &Document) -> Option<Item> {
    let known = document.protection.as_ref()?;
    let mode = match known.mode {
        ProtectionMode::ReadOnly => "read_only",
        ProtectionMode::Comments => "comments",
        ProtectionMode::TrackedChanges => "tracked_changes",
        ProtectionMode::Forms => "forms",
    };
    let item = Item::new("protection", "protection", String::new());
    Some(
        item.with("mode", mode)
            .with("password", known.lock.is_some()),
    )
}

pub(super) fn protect(
    scratch: &mut Scratch<Document>,
    restriction: Restriction,
    password: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let before = show(scratch.model(), language);
    let lock = ro_documents::lock(Owner::Word, password).map_err(|error| message(&error))?;
    let edit = scratch.model().protect(mode(restriction), lock);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    super::writer_review::prepare(scratch);
    Ok(vec![change(scratch, before, language)])
}

pub(super) fn unprotect(
    scratch: &mut Scratch<Document>,
    password: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let before = show(scratch.model(), language);
    let edit = scratch.model().unprotect(password);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![change(scratch, before, language)])
}

fn change(scratch: &Scratch<Document>, before: String, language: Language) -> Change {
    Change {
        at: "protection".into(),
        before,
        after: show(scratch.model(), language),
        ..Change::default()
    }
}
