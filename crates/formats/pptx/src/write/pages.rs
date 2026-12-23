//! Образцы и макеты: содержимое страниц и состав макетов у образца.

use std::collections::{BTreeSet, HashSet};

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_slides::{Layout, Presentation, Slide};

use super::parts::Parts;
use super::slide::{SlideWriter, Sources};
use super::{forget_unused, has_links};
use crate::PptxError;
use crate::read::{number, target};
use ro_drawing::children::Children;

/// Порядок внутри `sldMaster`.
const ORDER: &[&str] = &[
    "cSld",
    "clrMap",
    "sldLayoutIdLst",
    "transition",
    "timing",
    "hf",
    "txStyles",
    "extLst",
];
/// Наименьший номер образца и макета.
const FIRST: u32 = 0x8000_0000;

/// Записывает образцы и макеты. Возвращает часть каждого макета презентации.
pub(super) fn write<'a>(
    parts: &mut Parts<'a>,
    sources: &'a Sources<'a>,
    main: &str,
    deck: &Presentation,
) -> Result<Vec<String>, PptxError> {
    let origin = &sources.file.origin;
    for (at, (new, old)) in deck.masters.iter().zip(&origin.masters).enumerate() {
        if new.page != old.page {
            let index = new.page.source.and_then(|source| sources.index(source));
            let index = index.ok_or(PptxError::Pages)?;
            update(parts, sources, &new.page, (index, &new.part), Some(at))?;
        }
    }
    let mut used = HashSet::new();
    let mut placed = Vec::with_capacity(deck.layouts.len());
    for layout in deck.layouts.iter() {
        placed.push(write_layout(parts, sources, deck, layout, &mut used)?);
    }
    for master in 0..deck.masters.len() {
        list(parts, main, (deck, origin), &placed, master)?;
    }
    Ok(placed)
}

/// Макет как в файле: место в презентации могло сдвинуться.
fn is_same_page(new: &Slide, old: &Slide) -> bool {
    let moved = Slide {
        id: new.id,
        layout: new.layout,
        ..old.clone()
    };
    *new == moved
}

fn write_layout<'a>(
    parts: &mut Parts<'a>,
    sources: &'a Sources<'a>,
    deck: &Presentation,
    layout: &Layout,
    used: &mut HashSet<usize>,
) -> Result<String, PptxError> {
    let source = layout.page.source;
    let index = source.and_then(|source| sources.index(source));
    let owner = deck.masters.get(layout.master);
    let owner = owner.map_or("", |master| master.part.as_str());
    let Some(index) = index else {
        if owner.is_empty() {
            // Файл без образцов: писать нечего.
            return Ok(layout.part.clone());
        }
        return create(parts, sources, layout, owner);
    };
    let source = sources.part(index);
    let is_own = used.insert(index);
    let part = match is_own {
        true => source.to_owned(),
        false => parts.copy_slide(source)?,
    };
    if !is_own || !is_same_page(&layout.page, sources.slide(index)) {
        update(
            parts,
            sources,
            &layout.page,
            (index, &part),
            Some(layout.master),
        )?;
    }
    rename(parts, &part, &layout.name)?;
    Ok(part)
}

/// Переносит правки страницы в часть `part`, которая получена из страницы
/// файла `index`.
fn update<'a>(
    parts: &mut Parts<'a>,
    sources: &'a Sources<'a>,
    page: &Slide,
    (index, part): (usize, &str),
    master: Option<usize>,
) -> Result<(), PptxError> {
    let tree = sources.tree(index)?;
    let base = Some(sources.part(index).to_owned());
    let mut writer = SlideWriter::new(sources, master, &mut *parts, part.to_owned(), base);
    writer.is_layout = page.id.kind() != ro_slides::PageKind::Master(master.unwrap_or_default());
    writer.borrow_names(tree);
    let xml = writer.update(page, index)?;
    parts.package.replace(part, xml.into_bytes())?;
    let origin = sources.slide(index);
    if page.shapes != origin.shapes || page.background != origin.background {
        forget_unused(parts, part, tree)?;
    }
    match has_links(parts, sources, page, part)? {
        true => Ok(()),
        false => Err(PptxError::Pages),
    }
}

/// Макет, которого в файле не было.
fn create<'a>(
    parts: &mut Parts<'a>,
    sources: &'a Sources<'a>,
    layout: &Layout,
    owner: &str,
) -> Result<String, PptxError> {
    let empty = crate::blank::new_layout("", "", "", "");
    let part = parts.add(
        "ppt/slideLayouts/slideLayout",
        "presentationml.slideLayout",
        empty,
    )?;
    parts.relate(&part, "slideMaster", owner)?;
    let master = Some(layout.master);
    let mut writer = SlideWriter::new(sources, master, &mut *parts, part.clone(), None);
    writer.is_layout = true;
    let xml = writer.create_layout(layout)?;
    parts.package.replace(&part, xml.into_bytes())?;
    match has_links(parts, sources, &layout.page, &part)? {
        true => Ok(part),
        false => Err(PptxError::Pages),
    }
}

fn rename(parts: &mut Parts<'_>, part: &str, name: &str) -> Result<(), PptxError> {
    let tree = parts.package.xml(part)?;
    let Some(node) = tree.child(tree.root(), ns::SLIDE, "cSld") else {
        return Ok(());
    };
    if tree.attribute(node, "name").unwrap_or_default() == name {
        return Ok(());
    }
    let mut patch = Patch::new();
    patch.set_attribute(&tree, node, "name", Some(name));
    parts.package.patch(part, patch)?;
    Ok(())
}

/// Список макетов образца. Он меняется, только если макеты добавили или
/// удалили.
fn list(
    parts: &mut Parts<'_>,
    main: &str,
    (deck, origin): (&Presentation, &Presentation),
    placed: &[String],
    master: usize,
) -> Result<(), PptxError> {
    let own = deck.layouts.iter().zip(placed);
    let own = own.filter(|(layout, _)| layout.master == master);
    let now: Vec<&String> = own.map(|(_, part)| part).collect();
    let before = origin.layouts.iter();
    let before = before.filter(|layout| layout.master == master);
    let before: Vec<&String> = before.map(|layout| &layout.part).collect();
    if now == before {
        return Ok(());
    }
    let owner = &deck.masters[master].part;
    let taken = numbers(parts, main, deck)?;
    let mut free = (FIRST..=u32::MAX).filter(|id| !taken.contains(id));
    // Номера идут подряд за последним, пока есть место.
    let last = taken.last().copied().unwrap_or(FIRST);
    let mut next = last.checked_add(1);
    let relations = parts.package.relationships(owner)?;
    let tree = parts.package.xml(owner)?;
    let root = tree.root();
    let known = entries(&tree);
    let part_of = |node: NodeId| {
        let id = tree.attribute_ns(node, ns::REL, "id")?;
        target(&parts.package, &relations, &id)
    };
    let known: Vec<(NodeId, Option<String>)> = known
        .into_iter()
        .map(|node| (node, part_of(node)))
        .collect();
    let p = tree.prefix(root).to_owned();
    let r = tree.prefix_for(root, ns::REL);
    let r = r.unwrap_or_else(|| "r:".to_owned());
    let mut items = String::new();
    for part in &now {
        let node = known.iter().find(|(_, own)| own.as_ref() == Some(*part));
        if let Some((node, _)) = node {
            items.push_str(tree.raw(*node));
        } else if !before.contains(part) {
            let id = next.or_else(|| free.next()).ok_or(PptxError::Pages)?;
            next = next.and_then(|next| next.checked_add(1));
            let relation = parts.relate(owner, "slideLayout", part)?;
            items.push_str(&format!(
                "<{p}sldLayoutId id=\"{id}\" {r}id=\"{relation}\"/>"
            ));
        }
    }
    // Записи с оборванными ссылками программа не понимает и не трогает.
    for (node, _) in known.iter().filter(|(_, part)| part.is_none()) {
        items.push_str(tree.raw(*node));
    }
    let xml = match items.is_empty() {
        true => String::new(),
        false => format!("<{p}sldLayoutIdLst>{items}</{p}sldLayoutIdLst>"),
    };
    let mut patch = Patch::new();
    let mut children = Children::new(&tree, root, ORDER);
    children.set(&["sldLayoutIdLst"], xml);
    children.write(&mut patch);
    parts.package.patch(owner, patch)?;
    for relation in relations {
        let is_gone = !relation.is_external()
            && before.contains(&&relation.target)
            && !now.contains(&&relation.target);
        if is_gone {
            parts.package.remove_relationship(owner, &relation.id)?;
        }
    }
    Ok(())
}

fn entries(tree: &XmlTree) -> Vec<NodeId> {
    let list = tree.child(tree.root(), ns::SLIDE, "sldLayoutIdLst");
    list.into_iter()
        .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldLayoutId"))
        .collect()
}

/// Занятые номера: у образцов и макетов они общие.
fn numbers(parts: &Parts<'_>, main: &str, deck: &Presentation) -> Result<BTreeSet<u32>, PptxError> {
    let tree = parts.package.xml(main)?;
    let list = tree.child(tree.root(), ns::SLIDE, "sldMasterIdLst");
    let mut output: BTreeSet<u32> = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldMasterId"))
        .filter_map(|node| number(&tree, node, "id"))
        .collect();
    for master in deck.masters.iter().filter(|own| !own.part.is_empty()) {
        let tree = parts.package.xml(&master.part)?;
        let known = entries(&tree).into_iter();
        output.extend(known.filter_map(|node| number::<u32>(&tree, node, "id")));
    }
    Ok(output)
}
