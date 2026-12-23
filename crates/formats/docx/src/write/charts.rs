//! Диаграммы: новая часть для каждой вставленной и правленой.

use ro_codecs::Patch;
use ro_codecs::xml::escape_attribute;
use ro_drawing::chart::store;
use ro_opc::{Package, ns};
use ro_writer::charts::ChartSource;
use ro_writer::{Document, InlineObject};

use super::pictures::WP;
use crate::DocxError;
use crate::read::inline::{EMU, chart_link};
use crate::source::Source;

/// Правленая диаграмма получает свою часть: прежнюю мог показывать и другой
/// абзац. В исходной записи меняется только ссылка.
pub(crate) fn change(
    package: &mut Package,
    part: &str,
    source: &Source,
    document: &Document,
    patch: &mut Patch,
) -> Result<(), DocxError> {
    let paragraphs = document.paragraphs().iter();
    for object in paragraphs.flat_map(|own| own.content.objects()) {
        let known = object.origin.and_then(|at| source.objects.get(at as usize));
        let new = object.chart.as_ref().and_then(|own| own.source.as_ref());
        let (Some(known), Some(new)) = (known, new) else {
            continue;
        };
        if known.chart.as_ref() == Some(new) {
            continue;
        }
        let link = chart_link(&source.tree, known.node);
        let link = link.ok_or_else(super::content::unsupported_object)?;
        let id = relate(package, part, new)?;
        patch.replace(link.value_range, id);
        let others = source.objects.iter().filter(|own| {
            let other = chart_link(&source.tree, own.node);
            other.is_some_and(|other| other.value == link.value)
        });
        let is_single = others.count() == 1;
        let relationships = package.relationships(part)?;
        if is_single && relationships.iter().any(|own| own.id == link.value) {
            package.remove_relationship(part, &link.value)?;
        }
    }
    Ok(())
}

fn relate(package: &mut Package, part: &str, source: &ChartSource) -> Result<String, DocxError> {
    let name = store(package, "word", source)?;
    Ok(package.add_relationship(part, &format!("{}/chart", ns::REL), &name)?)
}

/// Запись новой диаграммы. `id` — номер рисунка в документе.
pub(super) fn frame(
    package: &mut Package,
    part: &str,
    (object, id): (&InlineObject, u32),
) -> Result<Option<String>, DocxError> {
    let source = object.chart.as_ref().and_then(|own| own.source.as_ref());
    let (Some(source), Some((width, height))) = (source, object.size) else {
        return Ok(None);
    };
    let relation = relate(package, part, source)?;
    let label = escape_attribute(&object.label);
    let (x, y) = ((width * EMU).round() as u32, (height * EMU).round() as u32);
    let wrap = object.image_wrap.unwrap_or(ro_writer::ImageWrap::Inline);
    let (begin, square, end) = crate::wrapping::tags(wrap);
    let chart = ns::CHART;
    Ok(Some(format!(
        r#"<w:drawing xmlns:w="{}" xmlns:wp="{WP}" xmlns:a="{}" xmlns:r="{}">{begin}<wp:extent cx="{x}" cy="{y}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>{square}<wp:docPr id="{id}" name="Chart {id}" descr="{label}"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri="{chart}"><c:chart xmlns:c="{chart}" r:id="{relation}"/></a:graphicData></a:graphic>{end}</w:drawing>"#,
        ns::WORD,
        ns::DRAWING,
        ns::REL
    )))
}
