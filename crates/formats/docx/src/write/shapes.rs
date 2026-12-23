//! Запись фигур и надписей. В прочитанных меняются только правленые свойства.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_drawing::diagram::{self, Ids};
use ro_drawing::figure::{
    body_properties_xml, change_body_properties, change_look, look_xml, piece,
};
use ro_opc::{Package, ns};
use ro_writer::figures::{BREAK, Body, Diagram, Figure, Paragraph, Side, Style};
use ro_writer::shapes::Base;
use ro_writer::{
    Alignment, Document, EmbeddedShape, ImageWrap, InlineObject, ObjectKind, PictureLook,
    TextFormat,
};

use super::pictures::WP;
use super::properties::Properties;
use crate::DocxError;
use crate::read::inline::{COMPATIBILITY, EMU};
use crate::read::shapes::{drawn, paragraphs, runs, words};
use crate::source::{Source, SourceObject};

const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
/// Вид новых абзацев: без отступов, которые даёт обычный стиль Word.
const TIGHT: [(&str, &str); 4] = [
    ("before", "0"),
    ("after", "0"),
    ("line", "240"),
    ("lineRule", "auto"),
];

fn figure(shape: Option<&EmbeddedShape>) -> Option<&Figure> {
    shape?.art.figure()
}

fn turn(figure: Option<&Figure>) -> PictureLook {
    PictureLook {
        rotation: figure.map_or(0, |own| own.rotation),
        ..PictureLook::default()
    }
}

/// Одинаковы ли фигуры для читателя.
pub(super) fn is_same(a: Option<&EmbeddedShape>, b: Option<&EmbeddedShape>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.art.is_same(&b.art),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Правка фигур, которые уже есть в файле.
pub(crate) fn change(
    package: &mut Package,
    part: &str,
    source: &Source,
    document: &Document,
    patch: &mut Patch,
) -> Result<(), DocxError> {
    let tree = &source.tree;
    let objects = document.paragraphs().iter();
    let objects = objects.flat_map(|own| own.content.objects());
    for object in objects.filter(|own| own.kind == ObjectKind::Shape) {
        let known = object.origin.and_then(|at| source.objects.get(at as usize));
        let Some(known) = known else { continue };
        let is_moved = object.size != known.size
            || object.image_wrap != crate::wrapping::placement(tree, known.node);
        let is_changed = object.shape != known.shape;
        if !is_moved && !is_changed {
            continue;
        }
        drop_fallback(tree, known.node, patch);
        let diagram = object.shape.as_ref().and_then(|own| own.art.diagram());
        if let Some(diagram) = diagram {
            if is_changed || object.size != known.size {
                let place = (&mut *package, part);
                update_diagram(place, source, known, (object, diagram), patch)?;
            }
            continue;
        }
        if is_changed {
            update(source, known, object, patch).ok_or_else(super::content::unsupported_object)?;
        }
    }
    Ok(())
}

/// Старая копия фигуры для Word 2007 после правки показывала бы прежний вид.
fn drop_fallback(tree: &XmlTree, drawing: NodeId, patch: &mut Patch) {
    let choice = tree.parent(drawing);
    let whole = choice.and_then(|choice| tree.parent(choice));
    let copy = whole.and_then(|whole| tree.child(whole, COMPATIBILITY, "Fallback"));
    if let Some(copy) = copy {
        patch.delete(tree.span(copy));
    }
}

fn emu((width, height): (f32, f32)) -> (i64, i64) {
    let side = |points: f32| i64::from((points * EMU).round() as i32);
    (side(width), side(height))
}

/// Схема получает новые части, в документе меняются только ссылки на них.
fn update_diagram(
    (package, part): (&mut Package, &str),
    source: &Source,
    known: &SourceObject,
    (object, new): (&InlineObject, &Diagram),
    patch: &mut Patch,
) -> Result<(), DocxError> {
    let tree = &source.tree;
    let failed = super::content::unsupported_object;
    let ids = Ids::of(tree, known.node).ok_or_else(failed)?;
    let before = crate::read::shapes::extent(tree, known.node);
    let after = match object.size == known.size {
        true => before,
        false => object.size.map(emu),
    };
    let place = (part, "word");
    let next = diagram::change(package, place, &ids, new, [before, after])?;
    let next = next.ok_or_else(failed)?;
    next.replace(tree, known.node, patch).ok_or_else(failed)?;
    let others = source.objects.iter();
    let others =
        others.filter(|own| Ids::of(tree, own.node).is_some_and(|own| own.0[0] == ids.0[0]));
    if others.count() == 1 {
        for id in diagram::outdated(package, part, &ids, Some(&next))? {
            package.remove_relationship(part, &id)?;
        }
    }
    Ok(())
}

/// Запись новой схемы. `id` — номер рисунка в документе.
pub(super) fn diagram_frame(
    package: &mut Package,
    part: &str,
    (object, id): (&InlineObject, u32),
) -> Result<Option<String>, DocxError> {
    let own = object.shape.as_ref().and_then(|own| own.art.diagram());
    let (Some(own), Some(size)) = (own, object.size) else {
        return Ok(None);
    };
    let (x, y) = emu(size);
    let Some(ids) = diagram::create(package, (part, "word"), own, (x, y))? else {
        return Ok(None);
    };
    let label = escape_attribute(&object.label);
    let wrap = object.image_wrap.unwrap_or(ImageWrap::Inline);
    let (begin, around, end) = crate::wrapping::tags(wrap);
    let graphic = ids.graphic_xml();
    Ok(Some(format!(
        r#"<w:drawing xmlns:w="{}" xmlns:wp="{WP}">{begin}<wp:extent cx="{x}" cy="{y}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>{around}<wp:docPr id="{id}" name="Diagram {id}" descr="{label}"/><wp:cNvGraphicFramePr/>{graphic}{end}</w:drawing>"#,
        ns::WORD
    )))
}

fn update(
    source: &Source,
    known: &SourceObject,
    object: &InlineObject,
    patch: &mut Patch,
) -> Option<()> {
    let tree = &source.tree;
    let node = drawn(tree, known.node)?;
    let (old, new) = (
        figure(known.shape.as_deref())?,
        figure(object.shape.as_deref())?,
    );
    let has_style = piece(tree, node, "style").is_some();
    change_look(
        tree,
        piece(tree, node, "spPr")?,
        (old, new),
        has_style,
        patch,
    );
    if old.rotation != new.rotation {
        let room = crate::turning::effect(turn(Some(new)), object.size.unwrap_or_default());
        crate::turning::margins(tree, known.node, room, patch)?;
    }
    let Some(body) = &new.body else {
        return Some(());
    };
    let plain = Body::default();
    let before = old.body.as_ref().unwrap_or(&plain);
    let properties = piece(tree, node, "bodyPr")?;
    change_body_properties(tree, properties, (before, body), patch);
    if before.paragraphs == body.paragraphs {
        return Some(());
    }
    let prefix = tree.prefix_for(tree.root(), ns::WORD)?;
    let text = Words {
        tree,
        prefix: &prefix,
    };
    match words(tree, node) {
        Some(content) => text.change(content, (before, body), patch),
        None => {
            let xml = text.content(body);
            let p = tree.prefix(node);
            let xml = format!("<{p}txbx>{xml}</{p}txbx>");
            patch.insert(tree.span(properties).start, xml);
        }
    }
    Some(())
}

/// Запись новой фигуры. `id` — номер рисунка в документе.
pub(super) fn frame(tree: &XmlTree, object: &InlineObject, id: u32) -> Option<String> {
    let figure = figure(object.shape.as_deref())?;
    let (width, height) = object.size?;
    let (x, y) = emu((width, height));
    let label = escape_attribute(&object.label);
    let wrap = object.image_wrap.unwrap_or(ImageWrap::Inline);
    let (begin, around, end) = crate::wrapping::tags(wrap);
    let room = crate::turning::effect(turn(Some(figure)), (width, height));
    let look = look_xml(figure, (x, y), "a:");
    let kind = match (figure.is_line, figure.is_text_box) {
        (true, _) => "<wps:cNvCnPr/>",
        (_, true) => "<wps:cNvSpPr txBox=\"1\"/>",
        _ => "<wps:cNvSpPr/>",
    };
    let text = Words { tree, prefix: "w:" };
    let body = figure.body.clone().unwrap_or_default();
    let text = match figure.is_line {
        true => String::new(),
        false => format!("<wps:txbx>{}</wps:txbx>", text.content(&body)),
    };
    let properties = body_properties_xml(&body, "wps:bodyPr");
    Some(format!(
        r#"<mc:AlternateContent xmlns:mc="{COMPATIBILITY}" xmlns:wps="{WPS}" xmlns:w="{}" xmlns:wp="{WP}" xmlns:a="{}"><mc:Choice Requires="wps"><w:drawing>{begin}<wp:extent cx="{x}" cy="{y}"/>{room}{around}<wp:docPr id="{id}" name="Shape {id}" descr="{label}"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri="{WPS}"><wps:wsp>{kind}<wps:spPr>{look}</wps:spPr>{text}{properties}</wps:wsp></a:graphicData></a:graphic>{end}</w:drawing></mc:Choice></mc:AlternateContent>"#,
        ns::WORD,
        ns::DRAWING,
    ))
}

/// Текст надписи в записи Word.
struct Words<'a> {
    tree: &'a XmlTree,
    prefix: &'a str,
}

/// Абзац файла и то, что из него прочитано.
type Sample<'a> = Option<(NodeId, &'a Paragraph)>;

fn alignment(side: Side) -> Alignment {
    match side {
        Side::Start => Alignment::Start,
        Side::Center => Alignment::Center,
        Side::End => Alignment::End,
        Side::Justify => Alignment::Justify,
    }
}

fn format(style: &Style) -> TextFormat {
    let color = style.color.as_ref().and_then(|color| match color.base {
        Base::Rgb(own) if color.changes.is_empty() => Some(own),
        _ => None,
    });
    TextFormat {
        bold: Some(style.bold),
        italic: Some(style.italic),
        underline: Some(style.underline),
        strike: Some(style.strike),
        half_points: Some((style.size / 50) as u16),
        color,
        font: style.font.clone(),
        ..TextFormat::default()
    }
}

impl Words<'_> {
    fn content(&self, body: &Body) -> String {
        let p = self.prefix;
        let mut paragraphs: String = body
            .paragraphs
            .iter()
            .map(|own| self.paragraph(own, None))
            .collect();
        // Word требует внутри надписи хотя бы один абзац.
        if paragraphs.is_empty() {
            paragraphs = format!("<{p}p/>");
        }
        format!("<{p}txbxContent>{paragraphs}</{p}txbxContent>")
    }

    /// Нетронутые абзацы остаются своей исходной записью.
    fn change(&self, node: NodeId, (old, new): (&Body, &Body), patch: &mut Patch) {
        let tree = self.tree;
        let nodes = paragraphs(tree, node);
        let known = |index: usize| Some((*nodes.get(index)?, old.paragraphs.get(index)?));
        let last = nodes.len().saturating_sub(1);
        let mut tail = String::new();
        for (index, paragraph) in new.paragraphs.iter().enumerate() {
            match known(index) {
                Some((_, before)) if before == paragraph => {}
                Some((node, _)) => {
                    patch.replace(tree.span(node), self.paragraph(paragraph, known(index)));
                }
                None => tail.push_str(&self.paragraph(paragraph, known(last))),
            }
        }
        for extra in nodes.iter().skip(new.paragraphs.len().max(1)) {
            patch.delete(tree.span(*extra));
        }
        let end = nodes.last().map(|node| tree.span(*node).end);
        if let Some(end) = end.or_else(|| tree.inner(node).map(|inner| inner.end)) {
            patch.insert(end, tail);
        }
    }

    fn paragraph(&self, paragraph: &Paragraph, sample: Sample<'_>) -> String {
        let (tree, p) = (self.tree, self.prefix);
        let own = sample.and_then(|(node, _)| tree.child(node, ns::WORD, "pPr"));
        let mut properties = Properties::paragraph(tree, p, own);
        properties.forget_identity(tree, own);
        if sample.is_none() {
            let sides = TIGHT.map(|(name, value)| format!(" {p}{name}=\"{value}\""));
            properties.set("spacing", format!("<{p}spacing{}/>", sides.concat()));
        }
        if sample.is_none_or(|(_, before)| before.side != paragraph.side) {
            properties.set_alignment(Some(alignment(paragraph.side)));
        }
        let known = sample.map_or_else(Vec::new, |(node, _)| runs(tree, node));
        // Знак абзаца хранит вид пустого абзаца.
        if paragraph.runs.is_empty() {
            let mark = own.and_then(|own| tree.child(own, ns::WORD, "rPr"));
            let before = sample.map(|(_, before)| &before.mark);
            properties.put("rPr", self.look(mark, before, &paragraph.mark));
        }
        let mut output = format!("<{p}p>{}", properties.to_xml());
        for (index, run) in paragraph.runs.iter().enumerate() {
            let at = index.min(known.len().saturating_sub(1));
            let before = sample.and_then(|(_, before)| before.runs.get(at));
            let node = known
                .get(at)
                .and_then(|(node, _)| tree.child(*node, ns::WORD, "rPr"));
            let look = self.look(node, before.map(|own| &own.style), &run.style);
            output.push_str(&format!("<{p}r>{look}{}</{p}r>", self.symbols(&run.text)));
        }
        output.push_str(&format!("</{p}p>"));
        output
    }

    /// Свойства участка. Из образца остаётся всё, чего нет в модели.
    fn look(&self, node: Option<NodeId>, before: Option<&Style>, style: &Style) -> String {
        let mut properties = Properties::run(self.tree, self.prefix, node);
        properties.remove("rPrChange");
        let before = before.map_or_else(TextFormat::default, format);
        properties.restyle(&before, &format(style));
        properties.to_xml()
    }

    fn symbols(&self, text: &str) -> String {
        let p = self.prefix;
        let mut output = String::new();
        let mut plain = String::new();
        let flush = |plain: &mut String, output: &mut String| {
            if !plain.is_empty() {
                let text = escape_text(plain);
                output.push_str(&format!("<{p}t xml:space=\"preserve\">{text}</{p}t>"));
                plain.clear();
            }
        };
        for symbol in text.chars() {
            let mark = match symbol {
                BREAK => "br",
                '\t' => "tab",
                other => {
                    plain.push(other);
                    continue;
                }
            };
            flush(&mut plain, &mut output);
            output.push_str(&format!("<{p}{mark}/>"));
        }
        flush(&mut plain, &mut output);
        output
    }
}
