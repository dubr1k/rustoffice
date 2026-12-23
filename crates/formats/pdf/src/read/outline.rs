//! Закладки. В файле это связанный список: у каждой есть ссылка на следующую
//! и на первую вложенную.

use std::collections::HashSet;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Dict, ObjRef, String as Text};
use ro_pdf::{Bookmark, BookmarkId};

use super::string::decode;
use super::target::Targets;

const MAX_BOOKMARKS: usize = 50_000;
const MAX_LEVEL: usize = 32;

#[derive(Default)]
pub(super) struct Outline {
    pub bookmarks: Vec<Bookmark>,
    /// Список оборван, зациклен или слишком велик.
    pub is_broken: bool,
}

pub(super) fn read<'a>(pdf: &'a Pdf, root: &Dict<'a>, targets: &Targets<'a>) -> Outline {
    let mut output = Outline::default();
    let Some(outlines) = root.get::<Dict<'a>>("Outlines") else {
        return output;
    };
    let mut seen: HashSet<ObjRef> = HashSet::new();
    let mut waiting = Vec::new();
    let mut follow = |dict: &Dict<'a>, key: &str, level: usize, waiting: &mut Vec<_>| {
        if !dict.contains_key(key) {
            return true;
        }
        let next = dict.get_ref(key).filter(|id| seen.insert(*id));
        waiting.extend(next.map(|id| (id, level)));
        next.is_some()
    };
    output.is_broken |= !follow(&outlines, "First", 0, &mut waiting);
    while let Some((id, level)) = waiting.pop() {
        let dict = pdf.xref().get::<Dict<'a>>(id.into());
        let origin = u16::try_from(id.gen_number);
        let (Some(dict), Ok(generation)) = (dict, origin) else {
            output.is_broken = true;
            continue;
        };
        if output.bookmarks.len() >= MAX_BOOKMARKS || level >= MAX_LEVEL {
            output.is_broken = true;
            break;
        }
        let title = dict.get::<Text<'_>>("Title");
        let number = output.bookmarks.len() as u32 + 1;
        output.bookmarks.push(Bookmark {
            id: BookmarkId(number),
            level,
            title: title
                .map(|title| decode(title.as_bytes()))
                .unwrap_or_default(),
            target: targets.read(&dict).target,
            is_open: dict.get::<i32>("Count").is_none_or(|count| count >= 0),
            origin: Some((id.obj_number, generation)),
        });
        // Вложенные идут раньше следующей, поэтому кладутся последними.
        output.is_broken |= !follow(&dict, "Next", level, &mut waiting);
        output.is_broken |= !follow(&dict, "First", level + 1, &mut waiting);
    }
    output
}
