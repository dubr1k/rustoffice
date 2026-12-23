//! Секции из расширения `p14:sectionLst`.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_slides::{Section, SlideId, free_section_id};

use super::number;

pub(crate) const SPACE: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";

/// Список секций файла.
pub(crate) fn list(tree: &XmlTree) -> Option<NodeId> {
    tree.descendants_named(tree.root(), SPACE, "sectionLst")
        .next()
}

/// Записи слайдов секции.
pub(crate) fn entries(tree: &XmlTree, section: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let list = tree.child(section, SPACE, "sldIdLst").into_iter();
    list.flat_map(|list| tree.children_named(list, SPACE, "sldId"))
}

/// Читает секции. Чужой файл может назвать слайд дважды, пропустить его или
/// перечислить не по порядку: слайды, сохранившие взаимный порядок, остаются в
/// своих секциях, остальные достаются секции предыдущего.
pub(super) fn read(tree: &XmlTree, slides: &[SlideId]) -> Vec<Section> {
    let nodes: Vec<NodeId> = list(tree)
        .into_iter()
        .flat_map(|list| tree.children_named(list, SPACE, "section"))
        .collect();
    let mut output: Vec<Section> = Vec::with_capacity(nodes.len());
    let mut home: HashMap<u32, (usize, usize)> = HashMap::new();
    let mut taken = std::collections::HashSet::new();
    for (index, node) in nodes.iter().enumerate() {
        let id = tree.attribute(*node, "id").unwrap_or_default();
        let id = id.trim().to_owned();
        let name = tree.attribute(*node, "name").unwrap_or_default();
        // Без годного идентификатора секцию не назвать: он выдаётся заново.
        let id = match is_guid(&id) && taken.insert(id.to_ascii_uppercase()) {
            true => id,
            false => {
                let seed = format!("{index}/{name}");
                let mut id = free_section_id(&seed, &[]);
                while !taken.insert(id.clone()) {
                    id = free_section_id(&id, &[]);
                }
                id
            }
        };
        output.push(Section {
            id,
            name: name.into_owned(),
            count: 0,
            source: Some(index),
        });
        for entry in entries(tree, *node) {
            if let Some(id) = number::<u32>(tree, entry, "id") {
                let order = home.len();
                home.entry(id).or_insert((index, order));
            }
        }
    }
    if output.is_empty() {
        return output;
    }
    let places: Vec<Option<(usize, usize)>> =
        slides.iter().map(|id| home.get(&id.0).copied()).collect();
    let steady = longest(&places);
    let kept = || steady.iter().zip(&places).filter(|(steady, _)| **steady);
    let first = kept().find_map(|(_, place)| *place);
    let mut current = first.map_or(0, |(section, _)| section);
    for (place, steady) in places.iter().zip(&steady) {
        if let (Some((section, _)), true) = (place, steady) {
            current = *section;
        }
        output[current].count += 1;
    }
    output
}

fn is_guid(text: &str) -> bool {
    let inner = text
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'));
    inner.is_some_and(|inner| {
        let lengths = inner.split('-').map(str::len);
        lengths.eq([8, 4, 4, 4, 12]) && inner.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
    })
}

/// Отмечает самую длинную возрастающую последовательность мест.
fn longest(places: &[Option<(usize, usize)>]) -> Vec<bool> {
    // Концы лучших последовательностей каждой длины.
    let mut ends: Vec<(usize, usize)> = Vec::new();
    let mut before = vec![None; places.len()];
    for (index, place) in places.iter().enumerate() {
        let Some((_, order)) = place else {
            continue;
        };
        let length = ends.partition_point(|(known, _)| known < order);
        before[index] = length.checked_sub(1).map(|at| ends[at].1);
        match ends.get_mut(length) {
            Some(end) => *end = (*order, index),
            None => ends.push((*order, index)),
        }
    }
    let mut output = vec![false; places.len()];
    let mut at = ends.last().map(|(_, index)| *index);
    while let Some(index) = at {
        output[index] = true;
        at = before[index];
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_slide_is_the_one_that_breaks_the_order() {
        let place = |order| Some((0, order));
        let places = [place(0), place(3), place(1), None, place(2)];
        assert_eq!(longest(&places), [true, false, true, false, true]);
        assert_eq!(longest(&[None, None]), [false, false]);
        assert_eq!(
            longest(&[place(1), place(1)])
                .iter()
                .filter(|x| **x)
                .count(),
            1
        );
    }

    #[test]
    fn identifiers_are_checked() {
        assert!(is_guid("{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"));
        assert!(is_guid(&free_section_id("Итоги", &[])));
        for wrong in [
            "",
            "{}",
            "521415D9-36F7-43E2-AB2F-B90AF26B5E84",
            "{521415D9-36F7-43E2-AB2F-B90AF26B5E8Ж}",
        ] {
            assert!(!is_guid(wrong), "{wrong}");
        }
    }
}
