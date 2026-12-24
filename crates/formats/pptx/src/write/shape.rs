//! Одна фигура: правка исходного XML или новая запись.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_drawing::diagram::Ids;
use ro_drawing::effects::effects_xml;
use ro_drawing::look::{
    change_line, color_xml, crop_xml, fill_xml, geometry_xml, line_xml, tone_xml,
};
use ro_opc::ns;
use ro_slides::shapes::{Color, Dash, Fill};
use ro_slides::{Anchor, BodyStyle, Flow, Group, HolderKey, Shape, ShapeId, ShapeKind};

use super::slide::SlideWriter;
use super::text::{change_levels, levels_xml, new_paragraphs};
use super::{depth, frame, table, text};
use crate::PptxError;
use crate::read::number;
use crate::read::shapes::{child_nodes, naming, non_visual, properties, transform, variants};
use ro_drawing::children::{Children, FILLS, PROPERTIES};

/// Известная фигура файла: её узел и прочитанная модель.
#[derive(Clone, Copy)]
pub(super) struct Known<'a> {
    pub tree: &'a XmlTree,
    pub part: &'a str,
    /// Образец слайда, на котором фигура лежит в файле.
    pub master: Option<usize>,
    pub node: NodeId,
    pub shape: &'a Shape,
}

/// Применяет замены к исходному XML фигуры.
fn apply(known: &Known<'_>, patch: Patch) -> Result<String, PptxError> {
    let span = known.tree.span(known.node);
    let xml = patch.apply_within(known.tree.source(), span);
    Ok(xml.map_err(|error| ro_opc::OpcError::Patch {
        part: known.part.to_owned(),
        error,
    })?)
}

/// Находит фигуру файла по номеру, в том числе внутри группы.
pub(super) fn locate<'a>(
    tree: &XmlTree,
    nodes: &[NodeId],
    shapes: &'a [Shape],
    id: ShapeId,
) -> Option<(NodeId, &'a Shape)> {
    nodes.iter().zip(shapes).find_map(|(node, shape)| {
        if shape.id == id {
            return Some((*node, shape));
        }
        let group = shape.group.as_ref()?;
        locate(tree, &child_nodes(tree, *node), &group.shapes, id)
    })
}

impl SlideWriter<'_, '_> {
    /// Полная запись фигуры для вставки в слайд.
    pub(super) fn shape_xml(&mut self, shape: &Shape) -> Result<String, PptxError> {
        let known = shape.source.and_then(|(slide, id)| self.known(slide, id));
        let Some(known) = known else {
            return self.new_shape(shape);
        };
        let is_foreign = self.base.as_deref() != Some(known.part);
        let is_copy = is_foreign || !self.claimed.insert(shape.source.map(|(_, id)| id));
        if !is_copy {
            return self.changed(&known, shape);
        }
        // Сначала фигура получает отношения этого слайда, потом правится: обе
        // замены могут коснуться одного атрибута.
        let tree = self.adopted(&known)?;
        let node = tree.elements(tree.root()).next();
        let own = Known {
            tree: &tree,
            part: known.part,
            master: known.master,
            node: node.ok_or(PptxError::MissingMedia)?,
            shape: known.shape,
        };
        let xml = self.changed(&own, shape)?;
        Ok(match is_foreign {
            true => self.declare(&known, xml),
            false => xml,
        })
    }

    /// XML фигуры с правками модели.
    fn changed(&mut self, known: &Known<'_>, shape: &Shape) -> Result<String, PptxError> {
        let mut patch = Patch::new();
        self.change(known, shape, &mut patch)?;
        apply(known, patch)
    }

    /// Копия исходной фигуры, все отношения которой принадлежат этому слайду.
    fn adopted(&mut self, known: &Known<'_>) -> Result<XmlTree, PptxError> {
        let tree = known.tree;
        let mut patch = Patch::new();
        let nodes = std::iter::once(known.node).chain(tree.descendants(known.node));
        for node in nodes {
            for attribute in tree.attributes(node) {
                if attribute.namespace != ns::REL || attribute.value.is_empty() {
                    continue;
                }
                let part = self.part.clone();
                let id = self.parts.adopt(known.part, &attribute.value, &part)?;
                // Номер, которого нет и в исходнике, становится пустым: здесь
                // под ним может лежать чужая часть.
                let id = id.unwrap_or_default();
                if id != attribute.value {
                    patch.replace(attribute.value_range, id);
                }
            }
        }
        let xml = apply(known, patch)?;
        let names: String = tree
            .declared(known.node)
            .into_iter()
            .filter(|(prefix, _)| *prefix != "xml")
            .map(|(prefix, uri)| {
                let uri = escape_attribute(uri);
                match prefix {
                    "" => format!(" xmlns=\"{uri}\""),
                    prefix => format!(" xmlns:{prefix}=\"{uri}\""),
                }
            })
            .collect();
        let limits = self.sources.file.package.limits();
        let whole = format!("<copy{names}>{xml}</copy>");
        Ok(XmlTree::parse(known.part, whole.as_bytes(), limits)?)
    }

    /// Дописывает пространства имён, которых нет в корне нового слайда.
    fn declare(&self, known: &Known<'_>, xml: String) -> String {
        let mut added = String::new();
        for (prefix, uri) in known.tree.declared(known.node) {
            if prefix.is_empty()
                || self
                    .names
                    .iter()
                    .any(|(own, known)| own == prefix && known == uri)
            {
                continue;
            }
            let name = format!("xmlns:{prefix}=");
            let is_used = xml.contains(&format!("{prefix}:"))
                || xml.contains(&format!("Requires=\"{prefix}"));
            if is_used && !xml.split('>').next().is_some_and(|tag| tag.contains(&name)) {
                added.push_str(&format!(" {name}\"{}\"", escape_attribute(uri)));
            }
        }
        if added.is_empty() {
            return xml;
        }
        let at = xml
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .unwrap_or(xml.len());
        format!("{}{added}{}", &xml[..at], &xml[at..])
    }

    /// Переносит различия модели и исходной фигуры.
    pub(super) fn change(
        &mut self,
        known: &Known<'_>,
        shape: &Shape,
        patch: &mut Patch,
    ) -> Result<(), PptxError> {
        let (tree, node, origin) = (known.tree, known.node, known.shape);
        let variants = variants(tree, node);
        for naming in variants.iter().filter_map(|node| naming(tree, *node)) {
            // В повреждённом файле номера повторяются, модель их развела.
            if number(tree, naming, "id") != Some(shape.id.0) {
                patch.set_attribute(tree, naming, "id", Some(&shape.id.0.to_string()));
            }
            if shape.name != origin.name {
                patch.set_attribute(tree, naming, "name", Some(&shape.name));
            }
            if shape.description != origin.description {
                let text = Some(shape.description.as_str()).filter(|text| !text.is_empty());
                patch.set_attribute(tree, naming, "descr", text);
            }
        }
        if variants.as_slice() != [node]
            && (shape.resource != origin.resource
                || shape.tone.correction != origin.tone.correction)
        {
            return Err(PptxError::Unsupported(ro_i18n::Phrase::new(
                "Составной рисунок с запасным вариантом",
                "Composite picture with fallback",
            )));
        }
        if variants.as_slice() != [node] {
            // Содержимое для нового PowerPoint программа не понимает и только
            // двигает, вместе с запасным.
            return match shape.frame == origin.frame {
                true => Ok(()),
                false => frame::write_variants(tree, &variants, (origin.frame, shape.frame), patch),
            };
        }
        if shape.holder != origin.holder {
            change_holder(tree, node, shape.holder.as_ref(), patch);
        }
        self.change_place(known, shape, patch)?;
        if let (Some(text), Some(before)) = (&shape.text, &origin.text)
            && let Some(body) = tree.child(node, ns::SLIDE, "txBody")
        {
            if text != before {
                let p = tree.prefix_for(body, ns::DRAWING).unwrap_or_default();
                let links = self.links(text, &p)?;
                text::write(tree, body, before, text, &links, patch);
            }
            if self.is_layout && shape.plain_text() != origin.plain_text() {
                own_prompt(tree, node, patch);
            }
            if shape.body != origin.body || shape.shrink != origin.shrink {
                change_body(tree, body, origin, shape, patch);
            }
        }
        if let (Some(new), Some(old)) = (&shape.table, &origin.table)
            && new != old
        {
            table::change(self, tree, node, (old, new), patch)?;
        }
        if let (Some(new), Some(old)) = (&shape.group, &origin.group)
            && (new != old || known.master != self.master || is_renumbered(tree, node, shape))
        {
            self.change_group(known, old, new, patch)?;
        }
        if shape.tone.correction != origin.tone.correction {
            ro_drawing::picture::patch_correction(tree, node, shape.tone.correction, patch)
                .ok_or_else(|| {
                    PptxError::Unsupported(ro_i18n::Phrase::new(
                        "Несколько коррекций одного рисунка",
                        "Multiple adjustments to one picture",
                    ))
                })?;
        }
        if shape.crop != origin.crop
            && let Some(fill) = tree.child(node, ns::SLIDE, "blipFill")
        {
            const ORDER: &[&str] = &["blip", "srcRect", "tile", "stretch"];
            let mut children = Children::new(tree, fill, ORDER);
            let p = tree.prefix_for(fill, ns::DRAWING);
            let p = p.unwrap_or_else(|| "a:".to_owned());
            children.set(&["srcRect"], crop_xml(shape.crop, &p));
            children.write(patch);
        }
        if shape.chart_source != origin.chart_source
            && let Some(source) = &shape.chart_source
        {
            self.change_chart(known, source, patch)?;
        }
        let size = |shape: &Shape| (shape.frame.width, shape.frame.height);
        if let Some(own) = &shape.diagram
            && (shape.diagram != origin.diagram || size(shape) != size(origin))
        {
            self.change_diagram(known, (own, shape.frame), patch)?;
        }
        if shape.kind == ShapeKind::Picture
            && shape.track.is_none()
            && shape.resource != origin.resource
            && let Some(name) = &shape.resource
        {
            let range = ro_drawing::picture::raster_embed(tree, node).ok_or_else(|| {
                PptxError::Unsupported(ro_i18n::Phrase::new(
                    "Нельзя заменить связанный или составной рисунок",
                    "Cannot replace a linked or composite picture",
                ))
            })?;
            let id = self.embed(name)?.ok_or(PptxError::MissingMedia)?;
            patch.replace(range, id);
        } else if shape.resource != origin.resource
            && let Some(name) = &shape.resource
            && let Some(blip) = tree.descendants_named(node, ns::DRAWING, "blip").next()
            && let Some(id) = self.embed(name)?
        {
            let embed = tree
                .attributes(blip)
                .into_iter()
                .find(|known| known.local == "embed" && known.namespace == ns::REL);
            if let Some(embed) = embed {
                patch.replace(embed.value_range, id);
            }
        }
        Ok(())
    }

    /// Правленая диаграмма получает свою часть: прежнюю мог показывать и
    /// другой слайд. Ненужную часть уберёт общая чистка.
    fn change_chart(
        &mut self,
        known: &Known<'_>,
        source: &ro_slides::ChartSource,
        patch: &mut Patch,
    ) -> Result<(), PptxError> {
        let (tree, node) = (known.tree, known.node);
        let chart = tree.descendants_named(node, ns::CHART, "chart").next();
        let link = chart.and_then(|chart| {
            let mut all = tree.attributes(chart).into_iter();
            all.find(|own| own.local == "id" && own.namespace == ns::REL)
        });
        let link = link.ok_or(PptxError::MissingMedia)?;
        let part = self.parts.chart(source)?;
        let id = self.parts.relate(&self.part, "chart", &part)?;
        let mut others = tree
            .descendants(tree.root())
            .flat_map(|node| tree.attributes(node))
            .filter(|own| own.namespace == ns::REL && own.value == link.value);
        if others.nth(1).is_none() {
            self.parts.forget(&self.part, &link.value)?;
        }
        patch.replace(link.value_range, id);
        Ok(())
    }

    fn change_diagram(
        &mut self,
        known: &Known<'_>,
        (own, frame): (&ro_slides::figures::Diagram, ro_slides::Frame),
        patch: &mut Patch,
    ) -> Result<(), PptxError> {
        let (tree, node) = (known.tree, known.node);
        let ids = Ids::of(tree, node).ok_or(PptxError::MissingMedia)?;
        let sizes = [known.shape.frame, frame];
        let next = self.parts.change_diagram(&self.part, &ids, own, sizes)?;
        next.replace(tree, node, patch)
            .ok_or(PptxError::MissingMedia)?;
        // На те же части мог ссылаться другой объект слайда.
        let all = tree.descendants(tree.root());
        let same = all
            .filter(|node| tree.local_name(*node) == "relIds")
            .filter_map(|node| tree.attribute_ns(node, ns::REL, "dm"));
        if same.filter(|id| **id == *ids.0[0]).count() < 2 {
            self.parts.forget_diagram(&self.part, &ids, &next)?;
        }
        Ok(())
    }

    /// Положение, геометрия и вид: всё, что лежит в `spPr`.
    fn change_place(
        &mut self,
        known: &Known<'_>,
        shape: &Shape,
        patch: &mut Patch,
    ) -> Result<(), PptxError> {
        let (tree, node, origin) = (known.tree, known.node, known.shape);
        let is_moved = shape.frame != origin.frame || shape.own.frame != origin.own.frame;
        let is_inside = tree.child(node, ns::SLIDE, "xfrm").is_none();
        let owner = properties(tree, node).filter(|_| is_inside);
        let has_own = transform(tree, node).is_some();
        // Существующее положение правится по числам, остальное — элементами.
        if is_moved && shape.own.frame && (has_own || owner.is_none()) {
            frame::write(tree, node, shape.frame, patch)?;
        }
        let Some(owner) = owner else {
            return Ok(());
        };
        let p = tree
            .prefix_for(owner, ns::DRAWING)
            .unwrap_or_else(|| "a:".to_owned());
        let mut children = Children::new(tree, owner, PROPERTIES);
        if is_moved && !shape.own.frame && has_own {
            children.set(&["xfrm"], String::new());
        } else if is_moved && shape.own.frame && !has_own {
            children.set(&["xfrm"], frame::new(shape.frame, &p, "xfrm", None));
        }
        if shape.geometry != origin.geometry {
            let xml = geometry_xml(&shape.geometry, &p);
            children.set(&["custGeom", "prstGeom"], xml);
        }
        // Стиль фигуры ссылается на тему образца. У другого образца она своя,
        // поэтому прежний вид записывается прямо.
        let is_pinned =
            known.master != self.master && tree.child(node, ns::SLIDE, "style").is_some();
        let lacks = |parent: NodeId, names: &[&str]| {
            let mut inner = tree.elements(parent);
            is_pinned && !inner.any(|node| names.contains(&tree.local_name(node)))
        };
        if shape.look.fill != origin.look.fill && shape.own.fill || lacks(owner, FILLS) {
            let xml = self.fill(&shape.look.fill, &p)?;
            children.set(FILLS, xml);
        } else if origin.own.fill && !shape.own.fill {
            children.set(FILLS, String::new());
        }
        if shape.look.line != origin.look.line && shape.own.line || is_pinned {
            match tree.child(owner, ns::DRAWING, "ln") {
                Some(line) => {
                    let new = &shape.look.line;
                    let mut old = origin.look.line.clone();
                    // Чего в линии не записано, то считается изменённым.
                    if is_pinned && tree.attribute(line, "w").is_none() {
                        old.width = new.width.wrapping_add(1);
                    }
                    if lacks(line, FILLS) {
                        old.fill = match new.is_none() {
                            true => Fill::Solid(Color::rgb([0; 3])),
                            false => Fill::None,
                        };
                    }
                    if lacks(line, &["prstDash", "custDash"]) {
                        old.dash = match new.dash {
                            Dash::Solid => Dash::Dot,
                            _ => Dash::Solid,
                        };
                    }
                    change_line(tree, line, &old, new, &p, patch);
                }
                None => children.set(&["ln"], line_xml(&shape.look.line, &p, "ln")),
            }
        } else if origin.own.line && !shape.own.line {
            children.set(&["ln"], String::new());
        }
        let has_style = tree.child(node, ns::SLIDE, "style").is_some();
        let effects = depth::Known {
            tree,
            owner,
            origin,
            is_pinned,
            has_style,
        };
        effects.write(shape, &p, &mut children);
        children.write(patch);
        Ok(())
    }

    fn change_group(
        &mut self,
        known: &Known<'_>,
        old: &Group,
        new: &Group,
        patch: &mut Patch,
    ) -> Result<(), PptxError> {
        let tree = known.tree;
        let nodes = child_nodes(tree, known.node);
        if new.space != old.space
            && let Some(node) = transform(tree, known.node)
        {
            frame::write_space(tree, node, new.space, patch);
        }
        let is_same = new.shapes.len() == old.shapes.len()
            && new
                .shapes
                .iter()
                .zip(&old.shapes)
                .all(|(new, old)| new.source == old.source);
        if is_same {
            for ((node, old), new) in nodes.iter().zip(&old.shapes).zip(&new.shapes) {
                let is_restyled = known.master != self.master;
                if new != old || is_restyled || is_renumbered(tree, *node, new) {
                    let inner = Known {
                        node: *node,
                        shape: old,
                        ..*known
                    };
                    self.change(&inner, new, patch)?;
                }
            }
            return Ok(());
        }
        let mut content = String::new();
        for shape in &new.shapes {
            content.push_str(&self.shape_xml(shape)?);
        }
        match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => {
                patch.replace(tree.span(*first).start..tree.span(*last).end, content);
            }
            _ => {
                if let Some(inner) = tree.inner(known.node) {
                    patch.insert(inner.end, content);
                }
            }
        }
        Ok(())
    }

    pub(super) fn fill(
        &mut self,
        fill: &ro_slides::shapes::Fill,
        p: &str,
    ) -> Result<String, PptxError> {
        let mut failure = None;
        let xml = fill_xml(fill, p, &mut |name| match self.embed(name) {
            Ok(id) => id,
            Err(error) => {
                failure = Some(error);
                None
            }
        });
        match failure {
            Some(error) => Err(error),
            None => Ok(xml),
        }
    }

    /// Отношение слайда к изображению.
    pub(super) fn embed(&mut self, name: &str) -> Result<Option<String>, PptxError> {
        let Some(target) = self.parts.picture(name)? else {
            return Ok(None);
        };
        let part = self.part.clone();
        self.parts.relate(&part, "image", &target).map(Some)
    }

    /// Отношения слайда к записи. PowerPoint 2010 и новее берёт её из `media`,
    /// более старый — из ссылки.
    fn track(&mut self, shape: &Shape, naming: String) -> Result<(String, String), PptxError> {
        const MEDIA: &str = "http://schemas.microsoft.com/office/2007/relationships/media";
        const LATER: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
        let Some(track) = &shape.track else {
            return Ok((naming, String::new()));
        };
        let part = self.part.clone();
        let kind = if track.is_video { "video" } else { "audio" };
        let naming = naming.trim_end_matches("/>");
        let naming =
            format!("{naming}><a:hlinkClick r:id=\"\" action=\"ppaction://media\"/></p:cNvPr>");
        if track.is_external {
            let link = self.parts.relate_external(&part, kind, &track.resource)?;
            return Ok((naming, format!("<a:{kind}File r:link=\"{link}\"/>")));
        }
        let target = self.parts.picture(&track.resource)?;
        let target = target.ok_or(PptxError::MissingMedia)?;
        let link = self.parts.relate(&part, kind, &target)?;
        let embed = self.parts.relate(&part, MEDIA, &target)?;
        let trim = match track.playback.trim {
            (0, 0) => String::new(),
            (from, tail) => format!("<p14:trim st=\"{from}\" end=\"{tail}\"/>"),
        };
        let track = format!(
            "<a:{kind}File r:link=\"{link}\"/><p:extLst><p:ext uri=\"{{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}}\">\
             <p14:media xmlns:p14=\"{LATER}\" r:embed=\"{embed}\">{trim}</p14:media></p:ext></p:extLst>"
        );
        Ok((naming, track))
    }

    fn new_shape(&mut self, shape: &Shape) -> Result<String, PptxError> {
        let naming = {
            let description = match shape.description.as_str() {
                "" => String::new(),
                text => format!(" descr=\"{}\"", escape_attribute(text)),
            };
            let link = shape.link.as_ref().filter(|_| shape.track.is_none());
            let link = link.map(|link| self.link_xml(link, "a:")).transpose()?;
            let own = format!(
                "<p:cNvPr id=\"{}\" name=\"{}\"{description}",
                shape.id.0,
                escape_attribute(&shape.name)
            );
            match link.as_deref() {
                None | Some("") => format!("{own}/>"),
                Some(link) => format!("{own}>{link}</p:cNvPr>"),
            }
        };
        let place = match shape.own.frame {
            true => frame::new(shape.frame, "a:", "xfrm", None),
            false => String::new(),
        };
        let look = {
            let fill = match shape.own.fill {
                true => self.fill(&shape.look.fill, "a:")?,
                false => String::new(),
            };
            let line = match shape.own.line {
                true => line_xml(&shape.look.line, "a:", "ln"),
                false => String::new(),
            };
            let effects = match shape.own.effects {
                true => effects_xml(&shape.look.effects, &[], "a:"),
                false => String::new(),
            };
            let solid = match (&shape.look.solid, shape.own.solid) {
                (Some(solid), true) => depth::xml(solid, "a:"),
                _ => String::new(),
            };
            format!("{fill}{line}{effects}{solid}")
        };
        let geometry = match (&shape.holder, shape.own.frame) {
            // Заполнитель берёт контур у макета.
            (Some(_), false) => String::new(),
            _ => geometry_xml(&shape.geometry, "a:"),
        };
        let holder = shape.holder.as_ref().map(holder_xml).unwrap_or_default();
        Ok(match shape.kind {
            ShapeKind::Picture => {
                let name = shape.resource.as_deref().unwrap_or_default();
                let id = self.embed(name)?.ok_or(PptxError::MissingMedia)?;
                let (naming, track) = self.track(shape, naming)?;
                let holder = format!("{holder}{track}");
                format!(
                    "<p:pic><p:nvPicPr>{naming}<p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr>{holder}</p:nvPr></p:nvPicPr>\
                     <p:blipFill><a:blip r:embed=\"{id}\">{}</a:blip>{}<a:stretch><a:fillRect/></a:stretch></p:blipFill>\
                     <p:spPr>{place}{geometry}{look}</p:spPr></p:pic>",
                    tone_xml(&shape.tone, "a:"),
                    crop_xml(shape.crop, "a:")
                )
            }
            ShapeKind::Line => format!(
                "<p:cxnSp><p:nvCxnSpPr>{naming}<p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{place}{geometry}{look}</p:spPr></p:cxnSp>"
            ),
            ShapeKind::Group => {
                let empty = Group::default();
                let group = shape.group.as_ref().unwrap_or(&empty);
                let mut content = String::new();
                for shape in &group.shapes {
                    content.push_str(&self.shape_xml(shape)?);
                }
                let place = frame::new(shape.frame, "a:", "xfrm", Some(group.space));
                // Контура у группы не бывает, а пустая заливка ничего не меняет.
                let fill = match &shape.look.fill {
                    Fill::None => String::new(),
                    fill => self.fill(fill, "a:")?,
                };
                let effects = &shape.look.effects;
                let effects = match effects.is_empty() {
                    true => String::new(),
                    false => effects_xml(effects, &[], "a:"),
                };
                format!(
                    "<p:grpSp><p:nvGrpSpPr>{naming}<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{place}{fill}{effects}</p:grpSpPr>{content}</p:grpSp>"
                )
            }
            ShapeKind::Table => {
                let empty = ro_slides::Table::default();
                let table = shape.table.as_ref().unwrap_or(&empty);
                let place = frame::new(shape.frame, "a:", "p:xfrm", None);
                format!(
                    "<p:graphicFrame><p:nvGraphicFramePr>{naming}<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr>{holder}</p:nvPr></p:nvGraphicFramePr>{place}\
                     <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\">{}</a:graphicData></a:graphic></p:graphicFrame>",
                    table::new(self, table)?
                )
            }
            ShapeKind::Figure => {
                let locks = match (shape.is_text_box, holder.is_empty()) {
                    (true, _) => "<p:cNvSpPr txBox=\"1\"/>",
                    (false, true) => "<p:cNvSpPr/>",
                    (false, false) => "<p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr>",
                };
                let style = shape.body.color.as_ref().map_or(String::new(), style_xml);
                let text = match shape.text.as_deref() {
                    None => String::new(),
                    Some(text) => format!(
                        "<p:txBody>{}{}{}</p:txBody>",
                        body_xml(&shape.body, shape.shrink),
                        levels_xml("a:", &shape.body.levels),
                        new_paragraphs("a:", text, &self.links(text, "a:")?)
                    ),
                };
                format!(
                    "<p:sp><p:nvSpPr>{naming}{locks}<p:nvPr>{holder}</p:nvPr></p:nvSpPr><p:spPr>{place}{geometry}{look}</p:spPr>{style}{text}</p:sp>"
                )
            }
            ShapeKind::Chart => {
                let source = shape.chart_source.as_ref().ok_or(PptxError::MissingMedia)?;
                let name = self.parts.chart(source)?;
                let id = self.parts.relate(&self.part, "chart", &name)?;
                let place = frame::new(shape.frame, "a:", "p:xfrm", None);
                let chart = ns::CHART;
                format!(
                    r#"<p:graphicFrame><p:nvGraphicFramePr>{naming}<p:cNvGraphicFramePr/><p:nvPr>{holder}</p:nvPr></p:nvGraphicFramePr>{place}<a:graphic><a:graphicData uri="{chart}"><c:chart xmlns:c="{chart}" r:id="{id}"/></a:graphicData></a:graphic></p:graphicFrame>"#
                )
            }
            ShapeKind::Diagram => {
                let own = shape.diagram.as_ref().ok_or(PptxError::MissingMedia)?;
                let ids = self.parts.diagram(&self.part, own, shape.frame)?;
                let place = frame::new(shape.frame, "a:", "p:xfrm", None);
                format!(
                    "<p:graphicFrame><p:nvGraphicFramePr>{naming}<p:cNvGraphicFramePr/><p:nvPr>{holder}</p:nvPr></p:nvGraphicFramePr>{place}{}</p:graphicFrame>",
                    ids.graphic_xml()
                )
            }
            ShapeKind::Unknown => return Err(PptxError::MissingMedia),
        })
    }
}

/// Отличается ли номер фигуры от записанного в файле.
pub(super) fn is_renumbered(tree: &XmlTree, node: NodeId, shape: &Shape) -> bool {
    let inner = shape.group.iter().flat_map(|group| &group.shapes);
    let mut inner = child_nodes(tree, node).into_iter().zip(inner);
    let own = variants(tree, node).into_iter();
    let own: Vec<ShapeId> = own
        .filter_map(|node| number(tree, naming(tree, node)?, "id").map(ShapeId))
        .collect();
    !own.is_empty() && !own.contains(&shape.id)
        || shape.group.is_some() && inner.any(|(node, shape)| is_renumbered(tree, node, shape))
}

/// Стиль, который задаёт только цвет текста: заливка и линия записаны прямо.
fn style_xml(color: &ro_slides::shapes::Color) -> String {
    let none =
        |name: &str| format!("<a:{name} idx=\"0\"><a:schemeClr val=\"accent1\"/></a:{name}>");
    format!(
        "<p:style>{}{}{}<a:fontRef idx=\"minor\">{}</a:fontRef></p:style>",
        none("lnRef"),
        none("fillRef"),
        none("effectRef"),
        color_xml(color, "a:")
    )
}

fn holder_xml(key: &HolderKey) -> String {
    let kind = key.kind.as_ref();
    let kind = kind.map_or(String::new(), |kind| {
        format!(" type=\"{}\"", escape_attribute(kind))
    });
    let index = key.index;
    let index = index.map_or(String::new(), |index| format!(" idx=\"{index}\""));
    format!("<p:ph{kind}{index}/>")
}

fn change_holder(tree: &XmlTree, node: NodeId, key: Option<&HolderKey>, patch: &mut Patch) {
    let owner = non_visual(tree, node).and_then(|node| tree.child(node, ns::SLIDE, "nvPr"));
    let Some(owner) = owner else {
        return;
    };
    match (tree.child(owner, ns::SLIDE, "ph"), key) {
        (Some(node), Some(key)) => {
            patch.set_attribute(tree, node, "type", key.kind.as_deref());
            let index = key.index.map(|index| index.to_string());
            patch.set_attribute(tree, node, "idx", index.as_deref());
        }
        (Some(node), None) => patch.delete(tree.span(node)),
        (None, Some(key)) => {
            let mut children = Children::new(tree, owner, &["ph"]);
            children.set(&["ph"], holder_xml(key));
            children.write(patch);
        }
        (None, None) => {}
    }
}

/// Отмечает, что подсказку макета задал автор: без отметки PowerPoint
/// показывает на слайдах обычную.
fn own_prompt(tree: &XmlTree, node: NodeId, patch: &mut Patch) {
    let holder = non_visual(tree, node)
        .and_then(|node| tree.child(node, ns::SLIDE, "nvPr"))
        .and_then(|node| tree.child(node, ns::SLIDE, "ph"));
    if let Some(holder) = holder {
        patch.set_attribute(tree, holder, "hasCustomPrompt", Some("1"));
    }
}

fn anchor_name(anchor: Anchor) -> &'static str {
    match anchor {
        Anchor::Top => "t",
        Anchor::Middle => "ctr",
        Anchor::Bottom => "b",
    }
}

fn flow_name(flow: Flow) -> &'static str {
    match flow {
        Flow::Horizontal => "horz",
        Flow::Down => "vert",
        Flow::Up => "vert270",
    }
}

const INSETS: [&str; 4] = ["lIns", "tIns", "rIns", "bIns"];

fn body_xml(body: &BodyStyle, shrink: (u32, u32)) -> String {
    let mut output = String::from("<a:bodyPr");
    let mut add = |name: &str, value: &str| output.push_str(&format!(" {name}=\"{value}\""));
    if let Some(flow) = body.flow {
        add("vert", flow_name(flow));
    }
    if let Some(wraps) = body.wraps {
        add("wrap", if wraps { "square" } else { "none" });
    }
    for (name, inset) in INSETS.iter().zip(body.insets) {
        if let Some(inset) = inset {
            add(name, &inset.to_string());
        }
    }
    if let Some(anchor) = body.anchor {
        add("anchor", anchor_name(anchor));
    }
    let fit = fit_xml(body.grows, shrink, "a:");
    match fit.is_empty() {
        true => output.push_str("/>"),
        false => output.push_str(&format!(">{fit}</a:bodyPr>")),
    }
    output
}

fn fit_xml(grows: bool, shrink: (u32, u32), p: &str) -> String {
    match (grows, shrink) {
        (true, _) => format!("<{p}spAutoFit/>"),
        (false, (0, 0)) => String::new(),
        (false, (font, line)) => format!(
            "<{p}normAutofit fontScale=\"{}\" lnSpcReduction=\"{line}\"/>",
            100_000 - font.min(99_000)
        ),
    }
}

fn change_body(tree: &XmlTree, body: NodeId, origin: &Shape, shape: &Shape, patch: &mut Patch) {
    let (old, new) = (&origin.body, &shape.body);
    let p = tree
        .prefix_for(body, ns::DRAWING)
        .unwrap_or_else(|| "a:".to_owned());
    if let Some(node) = tree.child(body, ns::DRAWING, "bodyPr") {
        if old.anchor != new.anchor {
            patch.set_attribute(tree, node, "anchor", new.anchor.map(anchor_name));
        }
        if old.flow != new.flow {
            patch.set_attribute(tree, node, "vert", new.flow.map(flow_name));
        }
        if old.wraps != new.wraps {
            let wrap = new.wraps.map(|wraps| if wraps { "square" } else { "none" });
            patch.set_attribute(tree, node, "wrap", wrap);
        }
        for ((name, old), new) in INSETS.iter().zip(old.insets).zip(new.insets) {
            if old != new {
                let value = new.map(|value| value.to_string());
                patch.set_attribute(tree, node, name, value.as_deref());
            }
        }
        if old.grows != new.grows || origin.shrink != shape.shrink {
            const ORDER: &[&str] = &[
                "prstTxWarp",
                "noAutofit",
                "normAutofit",
                "spAutoFit",
                "scene3d",
                "sp3d",
                "flatTx",
                "extLst",
            ];
            let mut children = Children::new(tree, node, ORDER);
            let xml = fit_xml(new.grows, shape.shrink, &p);
            children.set(&["noAutofit", "normAutofit", "spAutoFit"], xml);
            children.write(patch);
        }
    }
    if old.levels != new.levels {
        match tree.child(body, ns::DRAWING, "lstStyle") {
            Some(node) => change_levels(tree, node, &p, (&old.levels, &new.levels), patch),
            None => {
                let xml = levels_xml(&p, &new.levels);
                let after = tree.child(body, ns::DRAWING, "bodyPr");
                let at = after.map(|node| tree.span(node).end);
                let at = at.or_else(|| tree.inner(body).map(|inner| inner.start));
                if let Some(at) = at {
                    patch.insert(at, xml);
                }
            }
        }
    }
}
