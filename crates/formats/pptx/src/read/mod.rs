//! Разбор частей презентации.

pub(crate) mod comments;
pub(crate) mod links;
mod master;
mod preview;
pub(crate) mod sections;
pub(crate) mod shapes;
pub(crate) mod shows;
pub(crate) mod tables;
pub(crate) mod text;
pub(crate) mod timing;
pub(crate) mod transition;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::look::Context;
use ro_opc::{Package, Relationship, ns};
use ro_slides::{Presentation, Shape, ShapeId, Slide, SlideId};

use crate::PptxError;
use links::Links;
use master::Masters;
use shapes::ShapeReader;

pub(crate) struct Opened {
    pub presentation: Presentation,
    /// Части слайдов в порядке показа.
    pub parts: Vec<String>,
}

pub(crate) fn number<T: std::str::FromStr>(tree: &XmlTree, node: NodeId, name: &str) -> Option<T> {
    tree.attribute(node, name)?.trim().parse().ok()
}

pub(crate) fn flag(tree: &XmlTree, node: NodeId, name: &str) -> Option<bool> {
    let value = tree.attribute(node, name)?;
    Some(matches!(value.as_ref(), "1" | "true" | "on"))
}

pub(crate) fn related(
    package: &Package,
    source: &str,
    kind: &str,
) -> Result<Option<String>, PptxError> {
    let name = package.related(source, kind)?;
    Ok(name.filter(|name| package.contains(name)))
}

/// Номер слайда из записи списка. Номера выше предела формата заняты образцами
/// и макетами.
pub(crate) fn slide_id(tree: &XmlTree, node: NodeId, index: usize) -> SlideId {
    let id = number(tree, node, "id").filter(|id| *id < SlideId::LIMIT);
    SlideId(id.unwrap_or(index as u32))
}

/// Часть, на которую указывает отношение с этим идентификатором.
pub(crate) fn target(package: &Package, known: &[Relationship], id: &str) -> Option<String> {
    let known = known.iter().find(|known| known.id == id)?;
    (!known.is_external() && package.contains(&known.target)).then(|| known.target.clone())
}

pub(crate) fn read(package: &Package, main: &str) -> Result<Opened, PptxError> {
    let tree = package.xml(main)?;
    let root = tree.root();
    if !tree.is(root, ns::SLIDE, "presentation") {
        return Err(PptxError::NotPresentation(
            tree.qualified_name(root).to_owned(),
        ));
    }
    let mut presentation = Presentation::default();
    if let Some(size) = tree.child(root, ns::SLIDE, "sldSz") {
        let side = |name, fallback| {
            number::<i64>(&tree, size, name)
                .filter(|side| (1..=51_206_400).contains(side))
                .unwrap_or(fallback)
        };
        presentation.width = side("cx", presentation.width);
        presentation.height = side("cy", presentation.height);
    }
    let relationships = package.relationships(main)?;
    let mut parts = Vec::new();
    let list = tree.child(root, ns::SLIDE, "sldIdLst");
    let slides = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldId"));
    let mut known = Vec::new();
    for (index, node) in slides.enumerate() {
        let id = tree.attribute_ns(node, ns::REL, "id").unwrap_or_default();
        let part = target(package, &relationships, &id).ok_or_else(|| {
            let name = format!("sldId[{index}]");
            PptxError::Package(ro_opc::OpcError::MissingPart(name))
        })?;
        known.push((part, slide_id(&tree, node, index)));
    }
    let places: HashMap<String, SlideId> = known.iter().cloned().collect();
    let mut masters = Masters::new(package, master::default_levels(&tree), &places);
    masters.read_all(main)?;
    let authors = comments::Authors::read(package, main)?;
    for (part, id) in known {
        let mut slide = read_slide(&mut masters, &part, &places, &authors)?;
        let own = package.relationships(&part)?;
        let own = comments::part(package, &own);
        presentation.old_comments |= own.is_some_and(|(_, is_old)| is_old);
        slide.id = id;
        slide.source = Some(slide.id);
        remember(&mut slide.shapes, slide.id);
        presentation.slides.push(slide);
        parts.push(part);
    }
    let ids: Vec<SlideId> = presentation.slides.iter().map(|slide| slide.id).collect();
    presentation.sections = sections::read(&tree, &ids).into();
    let shows = shows::read(package, &tree, &relationships, &places);
    presentation.show_options = shows::options(package, main, &shows)?;
    presentation.custom_shows = shows.into();
    let theme = masters.masters.first().map(|known| &known.styles);
    let empty = ro_drawing::Styles::default();
    let (styles, standard) = tables::styles(package, main, theme.unwrap_or(&empty))?;
    presentation.table_styles = Arc::new(styles);
    presentation.table_style = standard;
    if !masters.masters.is_empty() {
        let known = masters.masters.into_iter();
        presentation.masters = known.map(|known| known.model).collect();
        presentation.layouts = Arc::new(masters.layouts);
    }
    attach_charts(package, &mut presentation);
    presentation.properties = ro_properties_format::read(package);
    presentation.macros = ro_vba::from_package(package, main);
    Ok(Opened {
        presentation,
        parts,
    })
}

/// Данные диаграмм слайдов, а за ними — макетов и образцов.
fn attach_charts(package: &Package, deck: &mut Presentation) {
    // Получаем карту цветов до изменения макетов и образцов.
    let themes: Vec<_> = deck
        .slides
        .iter()
        .chain(deck.layouts.iter().map(|layout| &layout.page))
        .chain(deck.masters.iter().map(|master| &master.page))
        .map(|page| {
            let theme = deck.theme(page);
            (theme.colors, theme.map)
        })
        .collect();
    let layouts = Arc::make_mut(&mut deck.layouts);
    let mut masters: Vec<_> = deck.masters.iter_mut().map(Arc::make_mut).collect();
    let pages = layouts.iter_mut().map(|layout| &mut layout.page);
    let own = masters.iter_mut().map(|master| &mut master.page);
    crate::chart::attach(
        package,
        deck.slides.iter_mut().chain(pages).chain(own).zip(themes),
    );
    layouts.iter_mut().for_each(|layout| layout.settle());
    masters.iter_mut().for_each(|master| master.settle());
}

fn read_slide(
    masters: &mut Masters<'_>,
    part: &str,
    slides: &HashMap<String, SlideId>,
    authors: &comments::Authors,
) -> Result<Slide, PptxError> {
    let package = masters.package;
    let layout = masters.layout_of(part)?;
    let (known, model) = masters.of(layout);
    let tree = package.xml(part)?;
    let root = tree.root();
    let relationships = package.relationships(part)?;
    let find = |id: &str| target(package, &relationships, id);
    let reader = ShapeReader {
        package,
        context: Context::new(&tree, &find),
        styles: &known.styles,
        palette: &known.palette,
        relationships: &relationships,
        links: Links {
            relationships: &relationships,
            slides: Some(slides),
        },
    };
    let mut shapes = reader.all(&known.model, model)?;
    unique_ids(&mut shapes);
    timing::playback(&tree, &mut shapes);
    let comments = comments::read(package, &relationships, authors, &shapes)?;
    let notes = match related(package, part, "notesSlide")? {
        Some(name) => shapes::notes(&package.xml(&name)?),
        None => String::new(),
    };
    Ok(Slide {
        shapes,
        notes,
        layout,
        hidden: flag(&tree, root, "show") == Some(false),
        shows_master: flag(&tree, root, "showMasterSp") != Some(false),
        background: master::background(&reader),
        map: master::own_map(&tree),
        effects: timing::effects(&reader.context),
        transition: transition::transition(&tree),
        comments,
        ..Slide::default()
    })
}

/// Повторы идентификаторов получают свободные номера: правка должна попадать
/// ровно в одну фигуру, в том числе внутри группы.
fn unique_ids(shapes: &mut [Shape]) {
    fn last(shapes: &[Shape]) -> u32 {
        let own = shapes.iter().map(|shape| {
            let inner = shape.group.as_ref().map_or(0, |group| last(&group.shapes));
            shape.id.0.max(inner)
        });
        own.max().unwrap_or(0)
    }
    fn assign(shapes: &mut [Shape], next: &mut u32, seen: &mut HashSet<ShapeId>) {
        for shape in shapes {
            if !seen.insert(shape.id) {
                *next = next.saturating_add(1);
                shape.id = ShapeId(*next);
                seen.insert(shape.id);
            }
            if let Some(group) = &mut shape.group {
                assign(&mut group.shapes, next, seen);
            }
        }
    }
    let mut next = last(shapes);
    assign(shapes, &mut next, &mut HashSet::new());
}

/// Запоминает, откуда при записи взять исходный XML фигуры.
fn remember(shapes: &mut [Shape], slide: SlideId) {
    for shape in shapes {
        shape.source = Some((slide, shape.id));
        if let Some(group) = &mut shape.group {
            remember(&mut group.shapes, slide);
        }
    }
}
