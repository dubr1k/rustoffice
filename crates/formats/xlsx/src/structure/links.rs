//! Гиперссылки листа: ячейки, на которых они стоят, и места, куда ведут.

use ro_calc::SheetId;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};

use super::context::{Context, ranges, set};
use super::track::Track;
use crate::XlsxError;

/// Обновляет перечень. Пустой схема запрещает, поэтому он удаляется.
pub(super) fn write(
    context: &Context,
    sheet: SheetId,
    tree: &XmlTree,
    list: NodeId,
    track: &Track,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let mut own = Patch::new();
    let (mut total, mut left) = (0, 0);
    for node in tree.elements(list) {
        total += 1;
        let text = tree.attribute(node, "ref").unwrap_or_default();
        let known = ranges(&text)?.into_iter();
        let pieces: Vec<_> = known.flat_map(|range| track.pieces(range)).collect();
        let Some((first, others)) = pieces.split_first() else {
            own.delete(tree.span(node));
            continue;
        };
        left += 1;
        set(tree, node, "ref", &first.to_string(), &mut own);
        // Кроме адреса там бывает свободный текст, он не меняется.
        let known = tree.attribute(node, "location");
        let location = known.and_then(|text| context.formula(&text, Some(sheet)).ok());
        if let Some(location) = &location {
            set(tree, node, "location", location, &mut own);
        }
        // У разошедшихся строк ссылка прежняя, но записана отдельно.
        let mut copies = String::new();
        for range in others {
            copies.push_str(&copy(tree, node, &range.to_string(), location.as_deref()));
        }
        own.insert(tree.span(node).end, copies);
    }
    if total > 0 && left == 0 {
        patch.delete(tree.span(list));
        return Ok(());
    }
    patch.append(own);
    Ok(())
}

/// Та же ссылка для другой области. Номер правки у каждой записи свой.
fn copy(tree: &XmlTree, node: NodeId, area: &str, location: Option<&str>) -> String {
    let start = tree.span(node).start;
    let mut text = tree.raw(node).to_owned();
    let mut attributes = tree.attributes(node);
    attributes.sort_by_key(|known| std::cmp::Reverse(known.full_range.start));
    for known in attributes {
        let is_own = known.namespace.is_empty();
        let value = match known.local {
            "uid" => None,
            "ref" if is_own => Some(area),
            "location" if is_own && location.is_some() => location,
            _ => continue,
        };
        match value {
            Some(value) => {
                let place = known.value_range.start - start..known.value_range.end - start;
                text.replace_range(place, &ro_codecs::xml::escape_attribute(value));
            }
            None => {
                let place = known.full_range.start - start..known.full_range.end - start;
                text.replace_range(place, "");
            }
        }
    }
    text
}
