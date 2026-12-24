//! Для каждого нового рисунка и диаграммы связываем часть пакета с рисунком в строке или с привязкой к абзацу.
use crate::DocxError;
use ro_codecs::xml::{XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_writer::Document;
use std::collections::BTreeMap;

pub(super) const WP: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";

pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    tree: &XmlTree,
    doc: &Document,
) -> Result<BTreeMap<String, String>, DocxError> {
    let mut result = BTreeMap::new();
    let mut id = tree
        .descendants_named(tree.root(), WP, "docPr")
        .filter_map(|n| tree.attribute(n, "id")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    for o in doc.paragraphs().iter().flat_map(|p| p.content.objects()) {
        if let (Some(_), None, Some(name)) = (&o.chart, o.origin, &o.resource) {
            id = id
                .checked_add(1)
                .ok_or_else(super::content::unsupported_object)?;
            if let Some(xml) = super::charts::frame(package, main, (o, id))? {
                result.insert(name.clone(), xml);
            }
            continue;
        }
        if let (Some(_), None, Some(name)) = (&o.shape, o.origin, &o.resource) {
            id = id
                .checked_add(1)
                .ok_or_else(super::content::unsupported_object)?;
            let xml = match super::shapes::frame(tree, o, id) {
                Some(xml) => Some(xml),
                None => super::shapes::diagram_frame(package, main, (o, id))?,
            };
            if let Some(xml) = xml {
                result.insert(name.clone(), xml);
            }
            continue;
        }
        if o.origin.is_some() {
            continue;
        }
        let (Some(data), Some(name), Some((w, h))) = (&o.image_data, &o.resource, o.size) else {
            continue;
        };
        id = id
            .checked_add(1)
            .ok_or_else(super::content::unsupported_object)?;
        let rel = relate(package, main, name, data)?;
        let label = escape_attribute(&o.label);
        let (x, y) = ((w * 12700.).round() as u32, (h * 12700.).round() as u32);
        let (begin, square, end) =
            crate::wrapping::tags(o.image_wrap.unwrap_or(ro_writer::ImageWrap::Inline));
        let effect = crate::turning::effect(o.look, (w, h));
        let source = crate::turning::source(o.look);
        let light = ro_drawing::picture::correction_xml(o.look.correction, "a:");
        let blip = if light.is_empty() {
            format!(r#"<a:blip r:embed="{rel}"/>"#)
        } else {
            format!(r#"<a:blip r:embed="{rel}">{light}</a:blip>"#)
        };
        let turn = crate::turning::turn(o.look);
        let xml = format!(
            r#"<w:drawing xmlns:w="{}" xmlns:wp="{WP}" xmlns:a="{}" xmlns:pic="{PIC}" xmlns:r="{}">
{begin}<wp:extent cx="{x}" cy="{y}"/>{effect}{square}<wp:docPr id="{id}" name="Image {id}" descr="{label}"/>
<wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>
<a:graphic><a:graphicData uri="{PIC}"><pic:pic>
<pic:nvPicPr><pic:cNvPr id="{id}" name="Image {id}"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill>{blip}{source}<a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm{turn}><a:off x="0" y="0"/><a:ext cx="{x}" cy="{y}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic></a:graphicData></a:graphic>{end}</w:drawing>"#,
            ns::WORD,
            ns::DRAWING,
            ns::REL
        );
        result.insert(name.clone(), xml);
    }
    Ok(result)
}

fn relate(
    package: &mut Package,
    main: &str,
    name: &str,
    data: &std::sync::Arc<[u8]>,
) -> Result<String, DocxError> {
    let mime = if name.ends_with(".png") {
        "image/png"
    } else {
        "image/jpeg"
    };
    // После удаления и повторной вставки в открытой копии часть могла остаться.
    if !package.contains(name) || package.part(name)? != data.as_ref() {
        package.add_media(name, mime, data.clone())?;
    }
    Ok(package.add_relationship(main, &format!("{}/image", ns::REL), name)?)
}

/// Для импортированного изображения сохраняем исходный узел со всеми его
/// свойствами. Ненужные отношения удаляет leftovers после обхода всего пакета.
pub(crate) fn replace(
    package: &mut Package,
    part: &str,
    source: &crate::source::Source,
    doc: &Document,
    patch: &mut ro_codecs::Patch,
) -> Result<(), DocxError> {
    for object in doc.paragraphs().iter().flat_map(|p| p.content.objects()) {
        let (Some(origin), Some(data), Some(name)) =
            (object.origin, &object.image_data, &object.resource)
        else {
            continue;
        };
        let node = source
            .objects
            .get(origin as usize)
            .ok_or_else(super::content::unsupported_object)?
            .node;
        let range = ro_drawing::picture::raster_embed(&source.tree, node)
            .ok_or_else(super::content::unsupported_object)?;
        let id = relate(package, part, name, data)?;
        patch.replace(range, id);
    }
    Ok(())
}
