//! Ссылки страницы.

use hayro_interpret::hayro_syntax::object::{Array, Name, Rect};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo;
use ro_pdf::Link;

use super::annotations::resolved;
use super::geometry::{bounds, to_page};
use super::target::Targets;

/// Признаки пометки, которую не показывают на экране: скрытая и невидимая.
const UNSEEN: i32 = 2 | 32;

pub(super) fn read<'a>(page: &Page<'a>, targets: &Targets<'a>) -> Vec<Link> {
    let Some(list) = page.raw().get::<Array<'a>>("Annots") else {
        return Vec::new();
    };
    let transform = to_page(page);
    let mut output = Vec::new();
    for (index, record) in resolved(&list).enumerate() {
        let Some(dict) = record else { continue };
        let subtype = dict.get::<Name<'_>>("Subtype");
        let is_seen = dict.get::<i32>("F").is_none_or(|flags| flags & UNSEEN == 0);
        if subtype.as_ref().map_or("", Name::as_str) != "Link" || !is_seen {
            continue;
        }
        let Some(rect) = dict.get::<Rect>("Rect") else {
            continue;
        };
        let found = targets.read(&dict);
        output.push(Link {
            origin: Some(index),
            rect: bounds(
                transform,
                kurbo::Rect::new(rect.x0, rect.y0, rect.x1, rect.y1),
            ),
            target: found.target,
            is_named: found.is_named,
        });
    }
    output
}
