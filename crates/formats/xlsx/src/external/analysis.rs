//! Модель данных RustOffice, сводные по ней и загрузки запросов. Хранятся в отдельной части
//! `customXml`: Excel её не читает, но сохраняет вместе с книгой.

use ro_calc::Range;
use ro_codecs::xml::{XmlTree, escape_text};
use ro_i18n::Phrase;
use ro_model::Model;
use ro_opc::{Package, ns};
use ro_sheets::{PivotId, PivotSource, PivotTable, QueryLoad, Workbook};
use serde::{Deserialize, Serialize};

use crate::XlsxError;

const SPACE: &str = "urn:rustoffice:sheets:analysis:1";
const MOVED: Phrase = Phrase::new(
    "ячейки сводной по модели переставили в другой программе, постройте её заново",
    "the cells of this model pivot table were rearranged in another program, build it again",
);
const ITEM: &str = "{0E6C2D5B-96C4-4B0E-8B0B-3C1F4E7A9D21}";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    model: Model,
    #[serde(default)]
    loads: Vec<QueryLoad>,
    /// Сводные по модели. Место каждой хранит имя книги.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pivots: Vec<PivotTable>,
}

fn part(package: &Package, main: &str) -> Result<Option<(String, String)>, XlsxError> {
    let relationships = package.relationships(main)?;
    let items = relationships.iter().filter(|own| own.is_kind("customXml"));
    for item in items.filter(|own| !own.is_external()) {
        let Ok(bytes) = package.part(&item.target) else {
            continue;
        };
        if !bytes
            .windows(SPACE.len())
            .any(|own| own == SPACE.as_bytes())
        {
            continue;
        }
        let Ok(tree) = XmlTree::parse(&item.target, bytes, package.limits()) else {
            continue;
        };
        if tree.is(tree.root(), SPACE, "analysis") {
            return Ok(Some((item.target.clone(), tree.text(tree.root()))));
        }
    }
    Ok(None)
}

/// Повреждённое описание не мешает открыть книгу.
pub(super) fn read(package: &Package, main: &str) -> Result<(Model, Vec<QueryLoad>), XlsxError> {
    let stored = stored(package, main)?;
    Ok((stored.model, stored.loads))
}

fn stored(package: &Package, main: &str) -> Result<Stored, XlsxError> {
    let text = part(package, main)?;
    let stored = text.and_then(|(_, text)| serde_json::from_str(&text).ok());
    Ok(stored.unwrap_or_default())
}

/// Ставит сводные по модели на их места. Если строки внутри сводной вставили в
/// другой программе, она остаётся обычными ячейками с пояснением.
pub(crate) fn attach(
    package: &Package,
    main: &str,
    workbook: &mut Workbook,
) -> Result<(), XlsxError> {
    let pivots = stored(package, main)?.pivots;
    if pivots.is_empty() {
        return Ok(());
    }
    let known = workbook.pivots();
    let used = known.fold((0, 0), |(id, cache), (_, own)| {
        (own.id.0.max(id), own.cache.max(cache))
    });
    for (next, mut pivot) in (1..).zip(pivots) {
        let area = pivot.area.as_deref().unwrap_or_default();
        let Some((sheet, range)) = workbook.report_area(area) else {
            continue;
        };
        let size = |range: Range| (range.rows(), range.columns());
        if size(range) != size(pivot.range) {
            pivot.lock = Some(MOVED);
        }
        pivot.range = range;
        pivot.id = PivotId(used.0 + next);
        pivot.cache = used.1 + next;
        let mut layouts = workbook.layouts.iter_mut();
        if let Some(layout) = layouts.find(|layout| layout.id == sheet) {
            layout.pivots.push(pivot);
        }
    }
    workbook.publish_pivots();
    Ok(())
}

/// Сводные книги в том виде, в каком их хранит файл.
fn pivots(workbook: &Workbook) -> Vec<PivotTable> {
    let own = workbook.pivots().map(|(_, pivot)| pivot);
    own.filter(|pivot| pivot.source == PivotSource::Model)
        .zip(1..)
        .map(|(pivot, number)| PivotTable {
            id: PivotId(number),
            cache: number,
            records: None,
            lock: None,
            ..pivot.clone()
        })
        .collect()
}

pub(crate) fn write(
    package: &mut Package,
    main: &str,
    workbook: &Workbook,
) -> Result<(), XlsxError> {
    let sources = &workbook.sources;
    let stored = Stored {
        model: sources.definition.clone(),
        loads: sources.loads.clone(),
        pivots: pivots(workbook),
    };
    if self::stored(package, main)? == stored {
        return Ok(());
    }
    let json = serde_json::to_string(&stored).unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <analysis xmlns=\"{SPACE}\">{}</analysis>",
        escape_text(&json)
    );
    if let Some((name, _)) = part(package, main)? {
        package.replace(&name, xml.into_bytes())?;
        return Ok(());
    }
    let name = package.free_name("customXml/item", "xml");
    package.add_part(&name, "application/xml", xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/customXml", ns::REL), &name)?;
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <ds:datastoreItem ds:itemID=\"{ITEM}\" \
         xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\">\
         <ds:schemaRefs><ds:schemaRef ds:uri=\"{SPACE}\"/></ds:schemaRefs></ds:datastoreItem>"
    );
    let properties = package.free_name("customXml/itemProps", "xml");
    package.add_part(
        &properties,
        "application/vnd.openxmlformats-officedocument.customXmlProperties+xml",
        xml.into_bytes(),
    )?;
    package.add_relationship(&name, &format!("{}/customXmlProps", ns::REL), &properties)?;
    Ok(())
}
