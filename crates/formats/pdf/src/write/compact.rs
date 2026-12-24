//! Полная пересборка файла. Дописанная правка оставила бы удалённые страницы
//! внутри, и их можно было бы достать.

use std::collections::HashSet;
use std::sync::Arc;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Dict, ObjectIdentifier};
use hayro_interpret::hayro_syntax::page::Page as Source;

use super::copier::{Copier, links};
use super::list;
use crate::PdfError;
use crate::syntax::{ObjectId, Trailer, Update};

/// Предел вложенности полей формы.
const MAX_LEVELS: usize = 64;

/// Объекты, которые уходят вместе со страницами: сами страницы, их пометки и
/// поля форм, у которых не осталось ни одного места на листе.
pub(super) fn leaving<'a>(
    removed: impl Iterator<Item = &'a Source<'a>>,
    kept: impl Iterator<Item = &'a Source<'a>>,
) -> HashSet<ObjectId> {
    let marks = |page: &Source<'_>| links(&list(page.raw(), "Annots")).collect::<Vec<_>>();
    let kept: HashSet<ObjectId> = kept.flat_map(marks).collect();
    let mut output = HashSet::new();
    for page in removed {
        let own = page.raw().obj_id();
        output.extend(own.map(|id| (id.obj_number, id.gen_number)));
        for mark in marks(page).into_iter().filter(|id| !kept.contains(id)) {
            output.insert(mark);
            let mut child = mark;
            for _ in 0..MAX_LEVELS {
                let get = |(number, generation): ObjectId| {
                    let id = ObjectIdentifier::new(number, generation);
                    page.xref().get::<Dict<'_>>(id)
                };
                let field = get(child).filter(|dict| !dict.contains_key("Popup"));
                let Some(parent) = field.and_then(|dict| dict.get_ref("Parent")) else {
                    break;
                };
                let parent = (parent.obj_number, parent.gen_number);
                let kids = get(parent).map(|dict| list(&dict, "Kids"));
                let kids = kids.unwrap_or_default();
                if kids.is_empty() || !links(&kids).all(|kid| output.contains(&kid)) {
                    break;
                }
                output.insert(parent);
                child = parent;
            }
        }
    }
    output
}

/// Новый файл из объектов, до которых можно дойти от каталога.
pub(super) fn compact(bytes: &[u8], leaving: &HashSet<ObjectId>) -> Result<Vec<u8>, PdfError> {
    without_maps(bytes, leaving, &HashSet::new())
}

/// Ссылка на прежнюю карту из другого объекта не должна вернуть удалённое.
/// Молча менять шрифт у других страниц тоже нельзя.
pub(super) fn without_maps(
    bytes: &[u8],
    leaving: &HashSet<ObjectId>,
    forbidden: &HashSet<ObjectId>,
) -> Result<Vec<u8>, PdfError> {
    let damaged = || PdfError::malformed("trailer");
    let trailer = Trailer::read(bytes).ok_or_else(damaged)?;
    let data: Arc<[u8]> = bytes.into();
    let pdf = Pdf::new(Arc::new(data)).map_err(|_| damaged())?;
    let mut copier = Copier::new(pdf.xref());
    leaving.iter().for_each(|id| copier.leave(*id));
    let mut update = Update::new(1);
    let mut entries = crate::syntax::Entries::default();
    for key in ["Root", "Info", "ID"] {
        if let Some(value) = trailer.entries.get(key) {
            entries.set(key, copier.value(value, &mut update)?);
        }
    }
    copier.finish(&mut update)?;
    if forbidden.iter().any(|id| copier.contains(*id)) {
        return Err(PdfError::Unsupported(ro_i18n::Phrase::new(
            "таблица распознанных символов используется и в другом объекте",
            "the recognized character map is also used by another object",
        )));
    }
    let header = bytes.get(..8).ok_or_else(damaged)?;
    Ok(update.into_file(header, entries))
}
