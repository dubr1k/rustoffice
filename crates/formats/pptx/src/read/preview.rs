//! Готовый вид объектов, которыми модель не управляет.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::diagram::{Ids, Store};
use ro_drawing::look::Context;
use ro_opc::ns;
use ro_slides::figures::Diagram;
use ro_slides::{Frame, Group, Layout, Master, Shape, ShapeKind};

use super::links::Links;
use super::shapes::{ShapeReader, child_nodes, frame, non_visual};
use super::{number, target};
use crate::PptxError;

/// Пространство имён рисунка SmartArt. Состав элементов в нём тот же, что у
/// фигур слайда.
const DIAGRAM: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";

const OFFICE: &str = "urn:schemas-microsoft-com:office:office";

impl ShapeReader<'_> {
    /// Вид внедрённого документа или SmartArt внутри `graphicFrame`.
    pub(super) fn preview(
        &self,
        node: NodeId,
        frame: Frame,
        master: &Master,
        layout: &Layout,
    ) -> Result<Option<Group>, PptxError> {
        let tree = self.context.tree;
        if let Some(group) = self.diagram(node, frame, master, layout)? {
            return Ok(Some(group));
        }
        // Картинка, которую программа-источник сохранила вместе с объектом.
        let picture = tree.descendants_named(node, ns::SLIDE, "pic").next();
        let Some(picture) = picture else {
            return Ok(self.old_picture(node).map(|resource| {
                around(Shape {
                    kind: ShapeKind::Picture,
                    resource: Some(resource),
                    frame,
                    ..Shape::default()
                })
            }));
        };
        let shape = self.shape(picture, master, layout)?;
        Ok(shape.resource.is_some().then(|| around(shape)))
    }

    /// Картинка объекта у PowerPoint 2007: она лежит в отдельной части VML,
    /// у фигуры с номером `spid`.
    fn old_picture(&self, node: NodeId) -> Option<String> {
        let tree = self.context.tree;
        let object = tree.descendants_named(node, ns::SLIDE, "oleObj").next()?;
        let id = tree.attribute(object, "spid")?;
        let mut parts = self.relationships.iter();
        let part = parts.find(|known| known.is_kind("vmlDrawing"))?;
        let part = target(self.package, self.relationships, &part.id)?;
        let drawing = self.package.xml(&part).ok()?;
        let shape = drawing.descendants(drawing.root()).find(|node| {
            drawing.local_name(*node) == "shape"
                && drawing.attribute(*node, "id").as_deref() == Some(&*id)
        })?;
        let mut inner = drawing.descendants(shape);
        let image = inner.find(|node| drawing.local_name(*node) == "imagedata")?;
        let image = drawing.attribute_ns(image, OFFICE, "relid")?;
        let relationships = self.package.relationships(&part).ok()?;
        target(self.package, &relationships, &image)
    }

    /// Узлы SmartArt. Без готового рисунка объект остаётся рамкой.
    pub(super) fn graph(&self, node: NodeId, frame: Frame) -> Option<Diagram> {
        let ids = Ids::of(self.context.tree, node)?;
        let store = Store::new(self.package, self.relationships);
        store.read(&ids, self.styles, Some((frame.width, frame.height)))
    }

    /// Рисунок, который PowerPoint сохраняет рядом с данными SmartArt.
    fn diagram(
        &self,
        node: NodeId,
        frame: Frame,
        master: &Master,
        layout: &Layout,
    ) -> Result<Option<Group>, PptxError> {
        let tree = self.context.tree;
        let ids = tree.descendants(node).find(|node| {
            tree.local_name(*node) == "relIds" && tree.attribute_ns(*node, ns::REL, "dm").is_some()
        });
        let data = ids.and_then(|node| tree.attribute_ns(node, ns::REL, "dm"));
        let data = data.and_then(|id| target(self.package, self.relationships, &id));
        let Some(data) = data else {
            return Ok(None);
        };
        let known = self.package.xml(&data)?;
        let extension = known
            .descendants(known.root())
            .find(|node| known.local_name(*node) == "dataModelExt");
        let id = extension.and_then(|node| known.attribute(node, "relId"));
        let part = id.and_then(|id| target(self.package, self.relationships, &id));
        let Some(part) = part else {
            return Ok(None);
        };
        let bytes = self.package.part(&part)?;
        let source = String::from_utf8_lossy(bytes).replace(DIAGRAM, ns::SLIDE);
        let inner = XmlTree::parse(&part, source.as_bytes(), self.package.limits())?;
        let relationships = self.package.relationships(&part)?;
        let find = |id: &str| target(self.package, &relationships, id);
        let reader = ShapeReader {
            package: self.package,
            context: Context::new(&inner, &find),
            styles: self.styles,
            palette: self.palette,
            relationships: &relationships,
            links: Links::NONE,
        };
        let Some(list) = inner.child(inner.root(), ns::SLIDE, "spTree") else {
            return Ok(None);
        };
        let mut shapes = Vec::new();
        for node in child_nodes(&inner, list) {
            let mut shape = reader.shape(node, master, layout)?;
            let text = text_frame(&inner, node).filter(|_| shape.text.is_some());
            let Some(area) = text else {
                shapes.push(shape);
                continue;
            };
            // Место текста задано отдельно от контура.
            let mut label = Shape {
                frame: area,
                geometry: Default::default(),
                look: Default::default(),
                ..shape.clone()
            };
            label.own.frame = true;
            shape.text = None;
            shapes.push(shape);
            shapes.push(label);
        }
        let space = Frame::new(0, 0, frame.width, frame.height);
        Ok((!shapes.is_empty()).then_some(Group { space, shapes }))
    }

    /// Запасной вид содержимого, которое понимает только новый PowerPoint.
    pub(super) fn fallback(
        &self,
        node: NodeId,
        master: &Master,
        layout: &Layout,
    ) -> Result<Option<Group>, PptxError> {
        let tree = self.context.tree;
        let part = |name: &str| {
            let mut all = tree.elements(node);
            all.find(|child| tree.local_name(*child) == name)
        };
        for name in ["Fallback", "Choice"] {
            let shapes = part(name).map(|part| child_nodes(tree, part));
            let known = shapes
                .into_iter()
                .flatten()
                .find(|node| non_visual(tree, *node).is_some());
            if let Some(node) = known {
                let shape = self.shape(node, master, layout)?;
                let is_visible = shape.resource.is_some()
                    || shape.group.is_some()
                    || shape.text.is_some()
                    || !shape.look.is_empty();
                if is_visible {
                    return Ok(Some(around(shape)));
                }
            }
        }
        Ok(None)
    }
}

/// Группа с одной фигурой на её собственном месте.
fn around(shape: Shape) -> Group {
    let space = Frame {
        rotation: 0,
        flips: (false, false),
        ..shape.frame
    };
    Group {
        space,
        shapes: vec![shape],
    }
}

/// Рамка текста `txXfrm`, если она отличается от рамки фигуры.
fn text_frame(tree: &XmlTree, node: NodeId) -> Option<Frame> {
    let own = tree.child(node, ns::SLIDE, "txXfrm")?;
    let at = tree.child(own, ns::DRAWING, "off")?;
    let size = tree.child(own, ns::DRAWING, "ext")?;
    let area = Frame {
        x: number(tree, at, "x")?,
        y: number(tree, at, "y")?,
        width: number(tree, size, "cx")?,
        height: number(tree, size, "cy")?,
        rotation: number(tree, own, "rot").unwrap_or(0),
        flips: (false, false),
    };
    (Some(area) != frame(tree, node)).then_some(area)
}
