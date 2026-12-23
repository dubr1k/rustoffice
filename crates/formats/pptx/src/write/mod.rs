//! Перенос изменений презентации в пакет.
//!
//! Слайд с прежним составом фигур меняется точечно. Если фигуры добавили,
//! удалили или переставили, их список собирается заново из исходного XML.

mod comments;
mod deck;
mod depth;
mod frame;
mod links;
mod notes;
mod pages;
mod parts;
mod sections;
mod shape;
mod shows;
mod slide;
mod style;
mod table;
mod text;
mod theme;
mod timing;
mod transition;
mod verify;

use std::collections::{BTreeSet, HashSet};

use ro_codecs::Patch;
use ro_codecs::xml::XmlTree;
use ro_opc::{Package, ns};
use ro_slides::{Layout, Presentation, Shape, Slide, SlideId, TableStyle};

use crate::read::related;
use crate::{PptxError, PptxFile};
use parts::Parts;
use slide::{SlideWriter, Sources};

pub(crate) use verify::verify;

/// Записанный пакет и часть каждого макета презентации.
pub(crate) struct Saved {
    pub package: Package,
    pub layouts: Vec<String>,
}

pub(crate) fn save(file: &PptxFile, presentation: &Presentation) -> Result<Saved, PptxError> {
    let is_regrouped = presentation.sections != file.origin.sections
        || presentation.custom_shows != file.origin.custom_shows;
    let options = shows::settled(presentation);
    let is_tuned = options != shows::settled(&file.origin);
    if presentation.slides == file.origin.slides
        && presentation.masters == file.origin.masters
        && presentation.layouts == file.origin.layouts
        && !is_regrouped
        && !is_tuned
    {
        let layouts = presentation.layouts.iter();
        return Ok(Saved {
            package: file.package.clone(),
            layouts: layouts.map(|layout| layout.part.clone()).collect(),
        });
    }
    let sources = Sources::new(file);
    let main = file.package.main_part()?;
    let mut parts = Parts::new(&file.package, &presentation.media)?;
    let old = file.origin.masters.iter();
    for (new, old) in presentation.masters.iter().zip(old) {
        if new.theme != old.theme {
            theme::write(&mut parts, &new.part, &old.theme, &new.theme)?;
        }
    }
    let layouts = pages::write(&mut parts, &sources, &main, presentation)?;
    let mut used = HashSet::new();
    let mut order = Vec::with_capacity(presentation.slides.len());
    let mut placed = Vec::with_capacity(presentation.slides.len());
    for (at, slide) in presentation.slides.iter().enumerate() {
        let layout = layouts.get(slide.layout.0 as usize);
        let layout = (
            layout.map_or("", String::as_str),
            presentation.layout(slide),
        );
        let part = write_slide(&mut parts, &sources, &main, layout, slide, &mut used)?;
        // Копия слайда своих примечаний в файле ещё не имеет.
        let origin = file.origin.slides.iter().zip(&file.parts);
        let mut origin = origin.filter(|(_, known)| **known == part);
        let origin = origin.next().map_or(&[][..], |(slide, _)| &slide.comments);
        comments::write(
            &mut parts,
            &main,
            &part,
            slide,
            origin,
            presentation.old_comments,
        )?;
        if !has_links(&parts, &sources, slide, &part)? {
            return Err(PptxError::Verification { slide: at + 1 });
        }
        placed.push(part);
    }
    let known: Vec<SlideId> = file.origin.slides.iter().map(|slide| slide.id).collect();
    let now: Vec<SlideId> = presentation.slides.iter().map(|slide| slide.id).collect();
    let is_same = known == now && placed == file.parts;
    if !is_same {
        for (part, slide) in placed.iter().zip(&presentation.slides) {
            order.push((slide.id, parts.relate(&main, "slide", part)?));
        }
        let left: BTreeSet<&String> = placed.iter().collect();
        for part in file.parts.iter().filter(|part| !left.contains(part)) {
            remove_slide(&mut parts, &main, part)?;
        }
        deck::write(&mut parts, &main, presentation, Some(&order))?;
    } else if is_regrouped {
        deck::write(&mut parts, &main, presentation, None)?;
    }
    if is_tuned {
        shows::options(&mut parts, &main, options)?;
    }
    table_styles(&mut parts, &main, presentation)?;
    Ok(Saved {
        package: parts.finish()?,
        layouts,
    })
}

/// Записывает слайд и возвращает его часть. `layout` — часть макета и он сам.
fn write_slide<'a>(
    parts: &mut Parts<'a>,
    sources: &'a Sources<'a>,
    main: &str,
    (layout, model): (&str, Option<&Layout>),
    slide: &Slide,
    used: &mut HashSet<usize>,
) -> Result<String, PptxError> {
    let file = sources.file;
    let index = slide.source.and_then(|source| sources.index(source));
    let master = model.map(|layout| layout.master);
    let Some(index) = index else {
        let part = parts.add(
            "ppt/slides/slide",
            "presentationml.slide",
            crate::blank::new_slide("", "", "", ""),
        )?;
        parts.relate(&part, "slideLayout", layout)?;
        let mut writer = SlideWriter::new(sources, master, &mut *parts, part.clone(), None);
        let xml = writer.create(slide)?;
        parts.package.replace(&part, xml.into_bytes())?;
        notes::write(parts, main, &part, &slide.notes)?;
        return Ok(part);
    };
    let (origin, source) = (&file.origin.slides[index], &file.parts[index]);
    let is_own = slide.id == origin.id && used.insert(index);
    let known = file.origin.layout(origin).map(|known| known.part.as_str());
    let is_moved = known != Some(layout);
    let part = match is_own {
        true if slide == origin && !is_moved => return Ok(source.clone()),
        true => source.clone(),
        false => parts.copy_slide(source)?,
    };
    let tree = sources.tree(index)?;
    let base = Some(source.clone());
    let mut writer = SlideWriter::new(sources, master, &mut *parts, part.clone(), base);
    writer.borrow_names(tree);
    let xml = writer.update(slide, index)?;
    parts.package.replace(&part, xml.into_bytes())?;
    if is_moved {
        for known in parts.package.relationships(&part)? {
            if known.is_kind("slideLayout") {
                parts.package.remove_relationship(&part, &known.id)?;
            }
        }
        parts.relate(&part, "slideLayout", layout)?;
    }
    if slide.shapes != origin.shapes || slide.background != origin.background {
        forget_unused(parts, &part, tree)?;
    }
    match is_own {
        true if slide.notes == origin.notes => {}
        true => notes::write(parts, main, &part, &slide.notes)?,
        false => notes::copy(parts, main, source, &part, (&origin.notes, &slide.notes))?,
    }
    Ok(part)
}

/// Номера отношений, на которые ссылается XML слайда.
fn used(tree: &XmlTree) -> HashSet<String> {
    let nodes = std::iter::once(tree.root()).chain(tree.descendants(tree.root()));
    nodes
        .flat_map(|node| tree.attributes(node))
        .filter(|attribute| attribute.namespace == ns::REL && !attribute.value.is_empty())
        .map(|attribute| attribute.value.into_owned())
        .collect()
}

/// Ведут ли все ссылки записанного слайда к его отношениям. Обрывы, которые
/// были в исходном файле, остаются.
fn has_links(
    parts: &Parts<'_>,
    sources: &Sources<'_>,
    slide: &Slide,
    part: &str,
) -> Result<bool, PptxError> {
    let file = sources.file;
    if parts.package.part(part).ok() == file.package.part(part).ok() {
        return Ok(true);
    }
    let lost =
        |package: &Package, part: &str, tree: &XmlTree| -> Result<HashSet<String>, PptxError> {
            let mut ids = used(tree);
            for known in package.relationships(part)? {
                ids.remove(&known.id);
            }
            Ok(ids)
        };
    let mut now = lost(&parts.package, part, &parts.package.xml(part)?)?;
    let source = slide.source.and_then(|source| sources.index(source));
    if let Some(index) = source.filter(|_| !now.is_empty()) {
        for id in lost(&file.package, sources.part(index), sources.tree(index)?)? {
            now.remove(&id);
        }
    }
    Ok(now.is_empty())
}

/// Убирает отношения, на которые слайд больше не ссылается: иначе удалённое
/// изображение осталось бы в файле.
fn forget_unused(parts: &mut Parts<'_>, part: &str, before: &XmlTree) -> Result<(), PptxError> {
    let relations = parts.package.relationships(part)?;
    let used = |tree: &XmlTree| -> HashSet<String> {
        let mut output = used(tree);
        // Рисунок SmartArt упомянут только в его данных.
        let data = relations
            .iter()
            .filter(|known| known.is_kind("diagramData"));
        for known in data
            .filter(|known| output.contains(&known.id))
            .collect::<Vec<_>>()
        {
            let tree = parts.package.xml(&known.target).ok();
            let drawing = tree.as_ref().and_then(parts::drawing_id);
            output.extend(drawing.map(|drawing| drawing.value.into_owned()));
        }
        output
    };
    let now = used(&parts.package.xml(part)?);
    let known = used(before);
    for relation in relations {
        if known.contains(&relation.id) && !now.contains(&relation.id) {
            parts.package.remove_relationship(part, &relation.id)?;
        }
    }
    Ok(())
}

/// Удаляет слайд и ссылки на него с других слайдов.
fn remove_slide(parts: &mut Parts<'_>, main: &str, part: &str) -> Result<(), PptxError> {
    let names: Vec<String> = parts.package.part_names().map(str::to_owned).collect();
    for name in names {
        if name == part || name == main || name.contains("_rels/") {
            continue;
        }
        let known = parts.package.relationships(&name)?.into_iter();
        let links: Vec<String> = known
            .filter(|known| !known.is_external() && known.target == part)
            .map(|known| known.id)
            .collect();
        // Заметки удалённого слайда уйдут вместе с ним.
        if links.is_empty() || name.contains("notesSlides/") {
            continue;
        }
        let tree = parts.package.xml(&name)?;
        let mut patch = Patch::new();
        for node in tree.descendants(tree.root()) {
            let id = tree.attribute_ns(node, ns::REL, "id");
            if tree.local_name(node).starts_with("hlink")
                && id.is_some_and(|id| links.iter().any(|link| *link == id))
            {
                patch.delete(tree.span(node));
            }
        }
        parts.package.patch(&name, patch)?;
        for id in links {
            parts.package.remove_relationship(&name, &id)?;
        }
    }
    for known in parts.package.relationships(main)? {
        if !known.is_external() && known.target == part {
            parts.package.remove_relationship(main, &known.id)?;
        }
    }
    Ok(())
}

/// Описывает стили таблиц, которых в файле ещё не было.
fn table_styles(
    parts: &mut Parts<'_>,
    main: &str,
    presentation: &Presentation,
) -> Result<(), PptxError> {
    fn collect<'a>(shapes: &'a [Shape], output: &mut BTreeSet<&'a str>) {
        for shape in shapes {
            if let Some(table) = &shape.table {
                output.insert(&table.style);
            }
            if let Some(group) = &shape.group {
                collect(&group.shapes, output);
            }
        }
    }
    let mut used = BTreeSet::new();
    let masters = presentation.masters.iter().map(|master| &master.page);
    let layouts = presentation.layouts.iter().map(|layout| &layout.page);
    for slide in presentation.slides.iter().chain(masters).chain(layouts) {
        collect(&slide.shapes, &mut used);
    }
    let built_in = TableStyle::built_in();
    let needed: Vec<&TableStyle> = built_in
        .iter()
        .filter(|style| used.contains(style.id.as_str()))
        .collect();
    if needed.is_empty() {
        return Ok(());
    }
    let part = match related(&parts.package, main, "tableStyles")? {
        Some(part) => part,
        None => {
            let part = "ppt/tableStyles.xml";
            let body = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<a:tblStyleLst xmlns:a=\"{}\" def=\"{}\"/>",
                ns::DRAWING,
                TableStyle::STANDARD
            );
            parts.package.add_part(
                part,
                "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml",
                body.into_bytes(),
            )?;
            parts.relate(main, "tableStyles", part)?;
            part.to_owned()
        }
    };
    let tree = parts.package.xml(&part)?;
    let root = tree.root();
    let p = tree.prefix(root).to_owned();
    let known: Vec<String> = tree
        .children_named(root, ns::DRAWING, "tblStyle")
        .filter_map(|node| Some(tree.attribute(node, "styleId")?.into_owned()))
        .collect();
    let added: String = needed
        .into_iter()
        .filter(|style| !known.contains(&style.id))
        .map(|style| table::style_xml(style, &p))
        .collect();
    if added.is_empty() {
        return Ok(());
    }
    let mut patch = Patch::new();
    match tree.inner(root) {
        Some(inner) => patch.insert(inner.end, added),
        None => {
            let tag = tree.open_tag(root);
            let name = tree.qualified_name(root);
            patch.replace(tag.end - 2..tag.end, format!(">{added}</{name}>"));
        }
    }
    parts.package.patch(&part, patch)?;
    Ok(())
}
