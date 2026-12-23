//! Образцы и макеты: заполнители, стили уровней, фон и тема.

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Styles;
use ro_drawing::look::Context;
use ro_opc::{Package, Relationship, ns};
use ro_slides::shapes::{Backdrop, Fill};
use ro_slides::{Layout, LayoutId, Level, Master, Slide, SlideId, levels_over};

use super::links::Links;
use super::shapes::ShapeReader;
use super::text::levels;
use super::{flag, number, related, remember, target, unique_ids};
use crate::PptxError;

/// Образец вместе с данными, которые нужны только при чтении.
pub(super) struct KnownMaster {
    pub model: Arc<Master>,
    pub styles: Styles,
    /// Палитра диаграмм.
    pub palette: ro_drawing::Palette,
}

/// Образцы и макеты. Каждая часть разбирается один раз.
pub(super) struct Masters<'a> {
    pub package: &'a Package,
    pub defaults: Vec<Level>,
    pub masters: Vec<KnownMaster>,
    pub layouts: Vec<Layout>,
    by_part: HashMap<String, LayoutId>,
    /// Слайды, на которые могут вести ссылки.
    slides: &'a HashMap<String, SlideId>,
}

/// Общие стили текста презентации.
pub(super) fn default_levels(tree: &XmlTree) -> Vec<Level> {
    let node = tree.child(tree.root(), ns::SLIDE, "defaultTextStyle");
    let context = Context::new(tree, &|_| None);
    node.map(|node| levels(&context, node)).unwrap_or_default()
}

impl<'a> Masters<'a> {
    pub fn new(
        package: &'a Package,
        defaults: Vec<Level>,
        slides: &'a HashMap<String, SlideId>,
    ) -> Self {
        Self {
            package,
            defaults,
            masters: Vec::new(),
            layouts: Vec::new(),
            by_part: HashMap::new(),
            slides,
        }
    }

    /// Читает образцы в порядке презентации со всеми их макетами.
    pub fn read_all(&mut self, main: &str) -> Result<(), PptxError> {
        let package = self.package;
        let tree = package.xml(main)?;
        let known = package.relationships(main)?;
        let list = tree.child(tree.root(), ns::SLIDE, "sldMasterIdLst");
        let ids = list
            .into_iter()
            .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldMasterId"));
        for node in ids {
            let id = tree.attribute_ns(node, ns::REL, "id").unwrap_or_default();
            if let Some(part) = target(package, &known, &id) {
                self.master(&part)?;
            }
        }
        Ok(())
    }

    fn master(&mut self, part: &str) -> Result<usize, PptxError> {
        let mut known = self.masters.iter();
        if let Some(index) = known.position(|known| known.model.part == part) {
            return Ok(index);
        }
        let package = self.package;
        let tree = package.xml(part)?;
        let root = tree.root();
        let relationships = package.relationships(part)?;
        let map = tree.child(root, ns::SLIDE, "clrMap");
        let map = map.map(|node| (&tree, node));
        let styles = Styles::read(package, part, map)?;
        let palette = ro_drawing::Palette::new(ro_drawing::Theme::read(package, part)?, map);
        let find = |id: &str| target(package, &relationships, id);
        let context = Context::new(&tree, &find);
        let texts = tree.child(root, ns::SLIDE, "txStyles");
        let style = |name: &str| {
            let node = texts.and_then(|texts| tree.child(texts, ns::SLIDE, name));
            let own = node.map(|node| levels(&context, node)).unwrap_or_default();
            levels_over(&own, &self.defaults)
        };
        // Надписи PowerPoint берут общие стили презентации, а не прочий стиль
        // образца: тот лишь дополняет недостающее.
        let other = texts.and_then(|texts| tree.child(texts, ns::SLIDE, "otherStyle"));
        let other = other.map(|node| levels(&context, node)).unwrap_or_default();
        let other = levels_over(&self.defaults, &other);
        let reader = ShapeReader {
            package,
            context,
            styles: &styles,
            palette: &palette,
            relationships: &relationships,
            links: Links {
                relationships: &relationships,
                slides: Some(self.slides),
            },
        };
        let mut model = Master {
            part: part.to_owned(),
            theme: styles.theme.clone(),
            title: style("titleStyle"),
            body: style("bodyStyle"),
            other,
            ..Master::default()
        };
        let id = SlideId::of_master(self.masters.len());
        model.page = page(&reader, id, &model)?;
        model.settle();
        self.masters.push(KnownMaster {
            model: Arc::new(model),
            styles,
            palette,
        });
        let index = self.masters.len() - 1;
        let list = tree.child(root, ns::SLIDE, "sldLayoutIdLst");
        let ids: Vec<String> = list
            .into_iter()
            .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldLayoutId"))
            .filter_map(|node| Some(tree.attribute_ns(node, ns::REL, "id")?.into_owned()))
            .collect();
        for id in ids {
            if let Some(part) = target(package, &relationships, &id) {
                self.layout(&part, index)?;
            }
        }
        Ok(index)
    }

    fn layout(&mut self, part: &str, master: usize) -> Result<LayoutId, PptxError> {
        if let Some(known) = self.by_part.get(part) {
            return Ok(*known);
        }
        let package = self.package;
        let tree = package.xml(part)?;
        let root = tree.root();
        let relationships = package.relationships(part)?;
        let find = |id: &str| target(package, &relationships, id);
        let known = &self.masters[master];
        let reader = ShapeReader {
            package,
            context: Context::new(&tree, &find),
            styles: &known.styles,
            palette: &known.palette,
            relationships: &relationships,
            links: Links {
                relationships: &relationships,
                slides: Some(self.slides),
            },
        };
        let id = LayoutId(self.layouts.len() as u32);
        let name = tree
            .child(root, ns::SLIDE, "cSld")
            .and_then(|node| tree.attribute(node, "name"));
        let mut layout = Layout {
            part: part.to_owned(),
            name: name.map(|name| name.into_owned()).unwrap_or_default(),
            kind: tree
                .attribute(root, "type")
                .map_or_else(|| "cust".to_owned(), |kind| kind.into_owned()),
            master,
            page: Slide {
                layout: id,
                shows_master: flag(&tree, root, "showMasterSp") != Some(false),
                map: own_map(&tree),
                ..page(&reader, SlideId::of_layout(id), &known.model)?
            },
            ..Layout::default()
        };
        layout.settle();
        self.layouts.push(layout);
        self.by_part.insert(part.to_owned(), id);
        Ok(id)
    }

    /// Макет слайда. Файл без макета получает пустой.
    pub fn layout_of(&mut self, slide: &str) -> Result<LayoutId, PptxError> {
        let package = self.package;
        let found = related(package, slide, "slideLayout")?;
        if let Some(known) = found.as_ref().and_then(|part| self.by_part.get(part)) {
            return Ok(*known);
        }
        let master = match &found {
            Some(part) => related(package, part, "slideMaster")?,
            None => None,
        };
        let master = match master {
            Some(part) => self.master(&part)?,
            None => self.empty_master(),
        };
        match found {
            Some(part) => self.layout(&part, master),
            None => {
                let id = LayoutId(self.layouts.len() as u32);
                self.layouts.push(Layout {
                    master,
                    ..Layout::default()
                });
                Ok(id)
            }
        }
    }

    fn empty_master(&mut self) -> usize {
        self.masters.push(KnownMaster {
            model: Arc::default(),
            styles: Styles::default(),
            palette: ro_drawing::Palette::default(),
        });
        self.masters.len() - 1
    }

    /// Образец и макет слайда.
    pub fn of(&self, layout: LayoutId) -> (&KnownMaster, &Layout) {
        let layout = &self.layouts[layout.0 as usize];
        (&self.masters[layout.master], layout)
    }
}

/// Страница со всеми фигурами. Заполнители макета берут свойства у образца,
/// у самого образца `master` ещё без заполнителей.
fn page(reader: &ShapeReader<'_>, id: SlideId, master: &Master) -> Result<Slide, PptxError> {
    let mut shapes = reader.all(master, &Layout::default())?;
    unique_ids(&mut shapes);
    remember(&mut shapes, id);
    Ok(Slide {
        id,
        source: Some(id),
        shapes,
        shows_master: true,
        background: background(reader),
        ..Slide::default()
    })
}

/// Карта цветов, которой макет или слайд заменяет карту образца.
pub(super) fn own_map(tree: &XmlTree) -> Option<[u8; 12]> {
    let node = tree.child(tree.root(), ns::SLIDE, "clrMapOvr")?;
    let own = tree.child(node, ns::DRAWING, "overrideClrMapping")?;
    Some(ro_drawing::color_map(tree, own))
}

pub(super) fn background(reader: &ShapeReader<'_>) -> Option<Backdrop> {
    let (context, tree) = (&reader.context, reader.context.tree);
    let node: NodeId = tree.path(tree.root(), ns::SLIDE, &["cSld", "bg"])?;
    if let Some(properties) = tree.child(node, ns::SLIDE, "bgPr") {
        let fill = context.fill(properties)?;
        return Some(Backdrop { fill });
    }
    let reference = tree.child(node, ns::SLIDE, "bgRef")?;
    let color = context.color_in(reference);
    let index = number::<usize>(tree, reference, "idx").unwrap_or(0);
    let fill = reader.styles.fill(index, color.as_ref());
    let fill = fill.or_else(|| color.map(Fill::Solid))?;
    Some(Backdrop { fill })
}

/// Отношения части, у которых есть внутренняя цель.
pub(super) type Relationships = [Relationship];
