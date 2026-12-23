//! Содержимое одного слайда.

use std::cell::OnceCell;
use std::collections::HashSet;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_slides::shapes::Backdrop;
use ro_slides::{Layout, Shape, ShapeId, Slide, SlideId};

use super::parts::Parts;
use super::shape::{Known, is_renumbered, locate};
use super::{timing, transition};
use crate::read::number;
use crate::read::shapes::shape_nodes;
use crate::read::transition::transition_node;
use crate::{PptxError, PptxFile};
use ro_drawing::children::Children;

/// Префиксы, под которыми пишутся новые элементы.
const USUAL: [(&str, &str); 3] = [("a", ns::DRAWING), ("r", ns::REL), ("p", ns::SLIDE)];

/// Страница файла: слайд, макет или образец.
struct Page<'a> {
    slide: &'a Slide,
    part: &'a str,
    master: Option<usize>,
    tree: OnceCell<XmlTree>,
}

/// Разобранные страницы файла: сначала слайды по порядку показа. Каждая
/// разбирается не больше одного раза.
pub(super) struct Sources<'a> {
    pub file: &'a PptxFile,
    pages: Vec<Page<'a>>,
}

impl<'a> Sources<'a> {
    pub fn new(file: &'a PptxFile) -> Self {
        let origin = &file.origin;
        let slides = origin.slides.iter().zip(&file.parts);
        let layouts = origin.layouts.iter();
        let layouts = layouts.map(|layout| (&layout.page, &layout.part));
        let masters = origin.masters.iter();
        let masters = masters.map(|master| (&master.page, &master.part));
        let pages = slides.chain(layouts).chain(masters);
        let pages = pages.map(|(slide, part)| Page {
            slide,
            part,
            master: origin.master_index(slide),
            tree: OnceCell::new(),
        });
        Self {
            file,
            pages: pages.collect(),
        }
    }

    pub fn index(&self, slide: SlideId) -> Option<usize> {
        let mut pages = self.pages.iter();
        pages.position(|known| known.slide.id == slide)
    }

    pub fn slide(&self, index: usize) -> &'a Slide {
        self.pages[index].slide
    }

    pub fn part(&self, index: usize) -> &'a str {
        self.pages[index].part
    }

    /// Образец страницы в исходном файле.
    pub fn master(&self, index: usize) -> Option<usize> {
        self.pages[index].master
    }

    pub fn tree(&self, index: usize) -> Result<&XmlTree, PptxError> {
        let slot = &self.pages[index].tree;
        if slot.get().is_none() {
            let tree = self.file.package.xml(self.pages[index].part)?;
            let _ = slot.set(tree);
        }
        Ok(slot.get().expect("дерево только что записано"))
    }
}

pub(super) struct SlideWriter<'p, 'a> {
    pub sources: &'a Sources<'a>,
    /// Образец слайда. От его темы зависят линии и заливки фигур.
    pub master: Option<usize>,
    pub parts: &'p mut Parts<'a>,
    /// Часть, в которую пишется слайд.
    pub part: String,
    /// Часть файла, идентификаторы отношений которой действуют и здесь.
    pub base: Option<String>,
    /// Пространства имён корня.
    pub names: Vec<(String, String)>,
    /// Фигуры источника, которые уже нашли своё место.
    pub claimed: HashSet<Option<ShapeId>>,
    /// Пишется макет: изменённую подсказку заполнителя он помечает.
    pub is_layout: bool,
}

impl<'p, 'a> SlideWriter<'p, 'a> {
    pub fn new(
        sources: &'a Sources<'a>,
        master: Option<usize>,
        parts: &'p mut Parts<'a>,
        part: String,
        base: Option<String>,
    ) -> Self {
        Self {
            sources,
            master,
            parts,
            part,
            base,
            names: Vec::new(),
            claimed: HashSet::new(),
            is_layout: false,
        }
    }

    /// Запоминает пространства имён, которые уже объявил корень.
    pub fn borrow_names(&mut self, tree: &XmlTree) {
        let names = tree.declared(tree.root()).into_iter();
        self.names = names
            .map(|(prefix, uri)| (prefix.to_owned(), uri.to_owned()))
            .collect();
    }

    /// Фигура файла по её номеру.
    pub fn known(&self, slide: SlideId, id: ShapeId) -> Option<Known<'a>> {
        let index = self.sources.index(slide)?;
        let tree = self.sources.tree(index).ok()?;
        let shapes = &self.sources.slide(index).shapes;
        let (node, shape) = locate(tree, &shape_nodes(tree), shapes, id)?;
        Some(Known {
            tree,
            part: self.sources.part(index),
            master: self.sources.master(index),
            node,
            shape,
        })
    }

    /// Новый XML слайда на основе слайда файла.
    pub fn update(&mut self, slide: &Slide, index: usize) -> Result<String, PptxError> {
        let sources = self.sources;
        let tree = sources.tree(index)?;
        let origin = sources.slide(index);
        let root = tree.root();
        let mut patch = Patch::new();
        self.declare_usual(tree, &mut patch);
        if slide.hidden != origin.hidden {
            let value = slide.hidden.then_some("0");
            patch.set_attribute(tree, root, "show", value);
        }
        if slide.shows_master != origin.shows_master {
            let value = (!slide.shows_master).then_some("0");
            patch.set_attribute(tree, root, "showMasterSp", value);
        }
        if slide.background != origin.background
            && let Some(node) = tree.child(root, ns::SLIDE, "cSld")
        {
            let xml = match &slide.background {
                Some(background) => self.background(background)?,
                None => String::new(),
            };
            let mut children = Children::new(tree, node, &["bg", "spTree"]);
            children.set(&["bg"], xml);
            children.write(&mut patch);
        }
        self.shapes(tree, slide, origin, &mut patch)?;
        if self.base.as_ref() != Some(&self.part) {
            forget_comments(tree, &mut patch);
        }
        if slide.transition != origin.transition {
            let (old, new) = (origin.transition.as_ref(), slide.transition.as_ref());
            transition::write(tree, old, new, &mut patch);
        }
        let gone = gone(&slide.shapes, &origin.shapes);
        let known = timing::alive(slide, &origin.effects);
        if timing::alive(slide, &slide.effects) != known {
            self.timing(tree, slide, origin, &mut patch);
        } else if !gone.is_empty() {
            forget_effects(tree, &gone, &mut patch);
        }
        let xml = patch.apply(tree.source());
        let xml = xml.map_err(|error| ro_opc::OpcError::Patch {
            part: self.part.clone(),
            error,
        })?;
        Ok(xml)
    }

    /// Новые элементы пишутся под обычными префиксами. Чего корень слайда не
    /// объявил, то добавляется.
    fn declare_usual(&mut self, tree: &XmlTree, patch: &mut Patch) {
        for (prefix, uri) in USUAL {
            if self.names.iter().any(|(known, _)| known == prefix) {
                continue;
            }
            let name = format!("xmlns:{prefix}");
            patch.set_attribute(tree, tree.root(), &name, Some(uri));
            self.names.push((prefix.to_owned(), uri.to_owned()));
        }
    }

    /// Собирает временную шкалу заново из эффектов модели.
    fn timing(&self, tree: &XmlTree, slide: &Slide, origin: &Slide, patch: &mut Patch) {
        let source = timing::Source {
            tree,
            effects: &origin.effects,
        };
        let xml = timing::timing_xml(slide, Some(source));
        match tree.child(tree.root(), ns::SLIDE, "timing") {
            Some(node) => patch.replace(tree.span(node), xml),
            None => {
                let known = transition_node(tree).map(|node| tree.span(node).end);
                if let Some(at) = known.or_else(|| transition::place(tree)) {
                    patch.insert(at, xml);
                }
            }
        }
    }

    fn shapes(
        &mut self,
        tree: &'a XmlTree,
        slide: &Slide,
        origin: &'a Slide,
        patch: &mut Patch,
    ) -> Result<(), PptxError> {
        let nodes = shape_nodes(tree);
        let is_same = slide.shapes.len() == origin.shapes.len()
            && slide
                .shapes
                .iter()
                .zip(&origin.shapes)
                .all(|(new, old)| new.source == old.source && new.source.is_some());
        if is_same {
            let index = self.sources.index(origin.id).unwrap_or_default();
            let is_restyled = self.sources.master(index) != self.master;
            for ((node, old), new) in nodes.iter().zip(&origin.shapes).zip(&slide.shapes) {
                if new != old || is_restyled || is_renumbered(tree, *node, new) {
                    let known = Known {
                        tree,
                        part: self.sources.part(index),
                        master: self.sources.master(index),
                        node: *node,
                        shape: old,
                    };
                    self.change(&known, new, patch)?;
                }
            }
            return Ok(());
        }
        let content = self.content(&slide.shapes)?;
        match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => {
                patch.replace(tree.span(*first).start..tree.span(*last).end, content);
            }
            _ => {
                let list = tree.path(tree.root(), ns::SLIDE, &["cSld", "spTree"]);
                let Some(list) = list else {
                    return Err(PptxError::MissingMedia);
                };
                let extra = tree.child(list, ns::SLIDE, "extLst");
                let at = extra.map(|node| tree.span(node).start);
                let at = at.or_else(|| tree.inner(list).map(|inner| inner.end));
                patch.insert(at.ok_or(PptxError::MissingMedia)?, content);
            }
        }
        Ok(())
    }

    fn content(&mut self, shapes: &[Shape]) -> Result<String, PptxError> {
        let mut content = String::new();
        for shape in shapes {
            content.push_str(&self.shape_xml(shape)?);
        }
        Ok(content)
    }

    /// Фон и фигуры страницы, которой в файле не было.
    fn fresh(&mut self, page: &Slide) -> Result<(String, String), PptxError> {
        self.names = USUAL
            .map(|(prefix, uri)| (prefix.to_owned(), uri.to_owned()))
            .to_vec();
        let background = match &page.background {
            Some(background) => self.background(background)?,
            None => String::new(),
        };
        Ok((background, self.content(&page.shapes)?))
    }

    /// XML макета, которого в файле не было.
    pub fn create_layout(&mut self, layout: &Layout) -> Result<String, PptxError> {
        let (background, content) = self.fresh(&layout.page)?;
        let mut attributes = String::new();
        if !layout.shows_master {
            attributes.push_str(" showMasterSp=\"0\"");
        }
        Ok(crate::blank::new_layout(
            &attributes,
            &layout.name,
            &background,
            &content,
        ))
    }

    /// XML слайда, которого в файле не было.
    pub fn create(&mut self, slide: &Slide) -> Result<String, PptxError> {
        let (background, content) = self.fresh(slide)?;
        let mut attributes = String::new();
        if !slide.shows_master {
            attributes.push_str(" showMasterSp=\"0\"");
        }
        if slide.hidden {
            attributes.push_str(" show=\"0\"");
        }
        let mut tail = String::new();
        if let Some(own) = &slide.transition {
            tail += &transition::transition_xml(own);
        }
        tail += &timing::timing_xml(slide, None);
        Ok(crate::blank::new_slide(
            &attributes,
            &background,
            &content,
            &tail,
        ))
    }

    fn background(&mut self, background: &Backdrop) -> Result<String, PptxError> {
        let fill = self.fill(&background.fill, "a:")?;
        Ok(format!(
            "<p:bg><p:bgPr>{fill}<a:effectLst/></p:bgPr></p:bg>"
        ))
    }
}

/// Примечания остаются у оригинала, поэтому копия на них не ссылается.
fn forget_comments(tree: &XmlTree, patch: &mut Patch) {
    let nodes = tree.descendants(tree.root());
    let links = nodes.filter(|node| tree.local_name(*node) == "commentRel");
    for owner in links.filter_map(|node| tree.parent(node)) {
        patch.delete(tree.span(owner));
    }
}

/// Номера фигур файла, которых на слайде больше нет.
fn gone(new: &[Shape], old: &[Shape]) -> HashSet<u32> {
    fn collect(shapes: &[Shape], output: &mut HashSet<u32>) {
        for shape in shapes {
            output.insert(shape.id.0);
            if let Some(group) = &shape.group {
                collect(&group.shapes, output);
            }
        }
    }
    let (mut left, mut known) = (HashSet::new(), HashSet::new());
    collect(new, &mut left);
    collect(old, &mut known);
    known.difference(&left).copied().collect()
}

/// Убирает эффекты удалённых фигур. Пустые группы времени исчезают вместе с
/// ними, а без единого эффекта — вся временная шкала.
fn forget_effects(tree: &XmlTree, gone: &HashSet<u32>, patch: &mut Patch) {
    let Some(timing) = tree.child(tree.root(), ns::SLIDE, "timing") else {
        return;
    };
    let is_gone =
        |node: NodeId| number::<u32>(tree, node, "spid").is_some_and(|shape| gone.contains(&shape));
    let targets: Vec<NodeId> = tree.descendants_named(timing, ns::SLIDE, "spTgt").collect();
    if !targets.iter().any(|node| is_gone(*node)) {
        return;
    }
    if targets.iter().all(|node| is_gone(*node)) {
        patch.delete(tree.span(timing));
        return;
    }
    // Узел времени исчезает, если все его цели удалены.
    let mut removed: Vec<std::ops::Range<usize>> = Vec::new();
    for node in tree.descendants(timing) {
        let is_step = ["par", "seq", "excl", "audio", "video"]
            .iter()
            .any(|name| tree.is(node, ns::SLIDE, name));
        let is_build = tree
            .parent(node)
            .is_some_and(|parent| tree.is(parent, ns::SLIDE, "bldLst"));
        let span = tree.span(node);
        if removed.iter().any(|known| known.contains(&span.start)) {
            continue;
        }
        let is_empty = if is_build {
            is_gone(node)
        } else if is_step {
            let mut inner = tree.descendants_named(node, ns::SLIDE, "spTgt").peekable();
            inner.peek().is_some() && inner.all(is_gone)
        } else {
            false
        };
        if is_empty {
            patch.delete(span.clone());
            removed.push(span);
        }
    }
}
