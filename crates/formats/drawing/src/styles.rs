//! Тема презентации: цвета, шрифты и наборы стилей фигур.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{OpcError, Package, ns};
use ro_shapes::{Color, Effects, Fill, Line, Solid, Theme};

use crate::look::Context;
use crate::parse_hex;

/// Тема вместе с наборами заливок, линий и эффектов, на которые фигуры
/// ссылаются номерами.
#[derive(Debug, Default)]
pub struct Styles {
    pub theme: Theme,
    tree: Option<XmlTree>,
    /// Изображения темы по идентификатору отношения.
    pictures: Vec<(String, String)>,
}

impl Styles {
    /// Читает тему, на которую ссылается часть. `map` — элемент `clrMap`.
    pub fn read(
        package: &Package,
        source: &str,
        map: Option<(&XmlTree, NodeId)>,
    ) -> Result<Self, OpcError> {
        let mut theme = Theme::default();
        if let Some((tree, node)) = map {
            theme.map = color_map(tree, node);
        }
        let part = package.related(source, "theme")?;
        let Some(part) = part.filter(|name| package.contains(name)) else {
            return Ok(Self {
                theme,
                ..Self::default()
            });
        };
        let tree = package.xml(&part)?;
        read_theme(&tree, &mut theme);
        let known = package.relationships(&part)?.into_iter();
        let pictures = known.filter(|known| !known.is_external());
        Ok(Self {
            theme,
            tree: Some(tree),
            pictures: pictures.map(|known| (known.id, known.target)).collect(),
        })
    }

    fn list(&self, name: &str) -> Vec<NodeId> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let list = tree
            .descendants_named(tree.root(), ns::DRAWING, name)
            .next();
        list.map_or(Vec::new(), |list| tree.elements(list).collect())
    }

    fn with<T>(
        &self,
        color: Option<&Color>,
        read: impl FnOnce(&Context<'_>) -> Option<T>,
    ) -> Option<T> {
        let find = |id: &str| {
            let mut known = self.pictures.iter();
            known
                .find(|(known, _)| known == id)
                .map(|(_, part)| part.clone())
        };
        read(&Context {
            tree: self.tree.as_ref()?,
            color,
            resource: &find,
        })
    }

    /// Заливка по номеру. С 1001 начинаются заливки фона.
    pub fn fill(&self, index: usize, color: Option<&Color>) -> Option<Fill> {
        let (name, index) = match index {
            1001.. => ("bgFillStyleLst", index - 1000),
            _ => ("fillStyleLst", index),
        };
        let node = *self.list(name).get(index.checked_sub(1)?)?;
        self.with(color, |context| context.fill_at(node))
    }

    pub fn line(&self, index: usize, color: Option<&Color>) -> Option<Line> {
        let node = *self.list("lnStyleLst").get(index.checked_sub(1)?)?;
        self.with(color, |context| Some(context.line(node, &Line::default())))
    }

    pub fn effects(&self, index: usize, color: Option<&Color>) -> Option<Effects> {
        let node = *self.list("effectStyleLst").get(index.checked_sub(1)?)?;
        self.with(color, |context| context.effects(node))
    }

    pub fn solid(&self, index: usize, color: Option<&Color>) -> Option<Solid> {
        let node = *self.list("effectStyleLst").get(index.checked_sub(1)?)?;
        self.with(color, |context| context.solid(node)).flatten()
    }
}

/// Карта цветов из `clrMap` или `overrideClrMapping`.
pub fn color_map(tree: &XmlTree, node: NodeId) -> [u8; 12] {
    let mut map = Theme::STRAIGHT;
    for attribute in tree.attributes(node) {
        let target = Theme::index(&attribute.value);
        if let (Some(at), Some(target)) = (Theme::mapped(attribute.local), target) {
            map[at] = target;
        }
    }
    map
}

/// Цвета, шрифты и название темы.
pub(crate) fn read_theme(tree: &XmlTree, theme: &mut Theme) {
    let root = tree.root();
    theme.name = tree
        .attribute(root, "name")
        .map(|name| name.into_owned())
        .unwrap_or_default();
    let scheme = tree
        .descendants_named(root, ns::DRAWING, "clrScheme")
        .next();
    for node in scheme.into_iter().flat_map(|scheme| tree.elements(scheme)) {
        let color = tree.elements(node).next().and_then(|color| {
            let value = tree
                .attribute(color, "lastClr")
                .or_else(|| tree.attribute(color, "val"))?;
            parse_hex(&value)
        });
        let index = Theme::index(tree.local_name(node));
        if let (Some(index), Some(color)) = (index, color) {
            theme.colors[usize::from(index)] = color;
        }
    }
    let font = |group: &str| {
        let node = tree.descendants_named(root, ns::DRAWING, group).next()?;
        let latin = tree.child(node, ns::DRAWING, "latin")?;
        Some(tree.attribute(latin, "typeface")?.into_owned())
    };
    theme.major = font("majorFont").unwrap_or_default();
    theme.minor = font("minorFont").unwrap_or_default();
}
