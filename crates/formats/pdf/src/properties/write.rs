//! Перенос свойств в словарь `Info` и пакет XMP.

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::Dict;
use ro_i18n::Phrase;
use ro_pdf::properties::Properties;

use super::xmp::{self, MEDIA, Place, XMP};
use super::{CREATED, HISTORY, MODIFIED, TECHNICAL, TEXTS, info, packet};
use crate::PdfError;
use crate::syntax::{Entries, Trailer, Update, reference, text_string};

const DATE: Phrase = Phrase::new("другая дата документа", "another document date");
const STRUCTURE: Phrase = Phrase::new("сведения этого файла", "the properties of this file");

/// Записывает изменённые свойства. Возвращает ссылку на новый пакет XMP для
/// каталога, если пакет был и изменился.
pub(crate) fn write(
    pdf: &Pdf,
    root: &Dict<'_>,
    (before, now): (&Properties, &Properties),
    trailer: &mut Trailer,
    update: &mut Update,
) -> Result<Option<String>, PdfError> {
    let mut changes: Vec<(&str, Option<Place>, &str)> = Vec::new();
    for (property, key, place) in TEXTS {
        let value = now.get(property);
        if value != before.get(property) {
            changes.push((key, Some(place), value));
        }
    }
    for ((key, place), old, new) in [
        (CREATED, &before.created, &now.created),
        (MODIFIED, &before.modified, &now.modified),
    ] {
        match (old == new, new.is_empty()) {
            (true, _) => {}
            (false, true) => changes.push((key, Some(place), "")),
            (false, false) => return Err(PdfError::Unsupported(DATE)),
        }
    }
    let is_lost = |old: &[(String, String)], new: &[(String, String)], key: &str| {
        let has = |all: &[(String, String)]| all.iter().any(|(name, _)| name == key);
        has(old) && !has(new)
    };
    for (key, place) in TECHNICAL {
        if is_lost(&before.technical, &now.technical, key) {
            changes.push((key, Some(place), ""));
        }
    }
    for (key, _) in &before.custom {
        if is_lost(&before.custom, &now.custom, key) {
            changes.push((key, None, ""));
        }
    }
    change_info(pdf, &changes, trailer, update)?;
    let Some(tree) = packet(root) else {
        return Ok(None);
    };
    let has_no_history = is_lost(&before.technical, &now.technical, HISTORY);
    let has_no_date = changes.iter().any(|(key, ..)| *key == MODIFIED.0);
    let is_gone = |namespace: &str, name: &str| {
        let mut places = changes.iter().filter_map(|(_, place, _)| *place);
        places.any(|Place(known, own, _)| known == namespace && own == name)
            || has_no_history && namespace == MEDIA
            || has_no_date && namespace == XMP && name == "MetadataDate"
    };
    let added = changes.iter().filter(|(.., value)| !value.is_empty());
    let added = added.filter_map(|(_, place, value)| Some(((*place)?, *value)));
    let added: Vec<(Place, &str)> = added.collect();
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let text = xmp::change(&tree, is_gone, &added).ok_or_else(unsupported)?;
    if text == tree.source() {
        return Ok(None);
    }
    let mut entries = Entries::default();
    entries.set("Type", "/Metadata");
    entries.set("Subtype", "/XML");
    // PDF/A требует, чтобы пакет лежал без сжатия.
    Ok(Some(update.add_plain(entries, text.as_bytes())))
}

fn change_info(
    pdf: &Pdf,
    changes: &[(&str, Option<Place>, &str)],
    trailer: &mut Trailer,
    update: &mut Update,
) -> Result<(), PdfError> {
    if changes.is_empty() {
        return Ok(());
    }
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let known = info(pdf, trailer);
    let mut entries = match &known {
        Some(dict) => Entries::parse(dict.data()).ok_or_else(unsupported)?,
        None => Entries::default(),
    };
    for (key, _, value) in changes {
        match value.is_empty() {
            true => entries.remove(key),
            false => entries.set(key, text_string(value)),
        }
    }
    let id = trailer.entries.get("Info").and_then(reference);
    match id.filter(|_| known.is_some()) {
        Some((number, generation)) => {
            let generation = u16::try_from(generation).map_err(|_| unsupported())?;
            update.replace((number, generation), entries.to_bytes());
        }
        None => {
            let link = update.add(entries.to_bytes());
            trailer.entries.set("Info", link);
        }
    }
    Ok(())
}
