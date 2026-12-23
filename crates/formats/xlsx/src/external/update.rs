//! Запись изменённых связей. Остальные части связей остаются байт в байт.

use std::sync::Arc;

use ro_calc::{BookLink, LinkKind, LinkedSheet, Value};
use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute, escape_text};
use ro_opc::{Package, ns};
use ro_sheets::Workbook;

use super::books::{Place, is_same, places, read};
use crate::write::after;
use crate::{XlsxError, XlsxFile};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml";
const REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink";
const PATH: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath";

pub(crate) fn write(
    file: &XlsxFile,
    workbook: &Workbook,
    package: &mut Package,
    tree: &XmlTree,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let links = workbook.book.links();
    let known = read(&file.package, &file.main, tree)?;
    let places = places(&file.package, &file.main, tree)?;
    let mut ids = Vec::new();
    for link in links {
        let own = link.origin.and_then(|at| known.get(at).zip(places.get(at)));
        match own {
            Some((known, place)) => {
                if let Some(part) = &place.part
                    && !is_same(known, link)
                {
                    update(package, part, known, link)?;
                }
                ids.push(place.id.clone());
            }
            None => ids.push(add(package, &file.main, link)?),
        }
    }
    let is_kept = |at: usize| links.iter().any(|link| link.origin == Some(at));
    for (_, place) in places.iter().enumerate().filter(|(at, _)| !is_kept(*at)) {
        remove(package, &file.main, place)?;
    }
    if places.iter().map(|place| &place.id).eq(&ids) {
        return Ok(());
    }
    let p = tree.prefix(tree.root());
    let items: String = ids
        .iter()
        .map(|id| {
            let id = escape_attribute(id);
            format!(
                "<{p}externalReference xmlns:r=\"{}\" r:id=\"{id}\"/>",
                ns::REL
            )
        })
        .collect();
    let list = match items.is_empty() {
        true => String::new(),
        false => format!("<{p}externalReferences>{items}</{p}externalReferences>"),
    };
    match tree.child(tree.root(), ns::SHEET, "externalReferences") {
        Some(node) => patch.replace(tree.span(node), list),
        None => patch.insert(after(tree, &["sheets", "functionGroups"]), list),
    }
    Ok(())
}

fn remove(package: &mut Package, main: &str, place: &Place) -> Result<(), XlsxError> {
    match &place.part {
        Some(part) => package.remove_part(main, part)?,
        None => package.remove_relationship(main, &place.id)?,
    }
    Ok(())
}

fn add(package: &mut Package, main: &str, link: &BookLink) -> Result<String, XlsxError> {
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let start = match folder {
        "" => "externalLinks/externalLink".to_owned(),
        folder => format!("{folder}/externalLinks/externalLink"),
    };
    let part = package.free_name(&start, "xml");
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <externalLink xmlns=\"{}\">{}</externalLink>",
        ns::SHEET,
        book("", "rId1", "", link),
    );
    package.add_part(&part, TYPE, body.into_bytes())?;
    package.restore_relationship(&part, "rId1", PATH, &link.target, true)?;
    Ok(package.add_relationship(main, REL, &part)?)
}

fn update(
    package: &mut Package,
    part: &str,
    known: &BookLink,
    link: &BookLink,
) -> Result<(), XlsxError> {
    let tree = package.xml(part)?;
    let node = tree.child(tree.root(), ns::SHEET, "externalBook");
    let Some(node) = node.filter(|_| link.kind == LinkKind::Workbook) else {
        return Ok(());
    };
    let id = tree.attribute_ns(node, ns::REL, "id").unwrap_or_default();
    let is_moved = known.target != link.target;
    // Другие адреса той же книги верны, пока связь ведёт к ней.
    let own = ["sheetNames", "definedNames", "sheetDataSet"];
    let kept = tree
        .elements(node)
        .filter(|child| !is_moved && !own.iter().any(|name| tree.is(*child, ns::SHEET, name)));
    let kept: String = kept.map(|child| tree.raw(child)).collect();
    let text = book(tree.prefix(node), &id, &kept, link);
    let mut patch = Patch::new();
    patch.replace(tree.span(node), text);
    package.patch(part, patch)?;
    if is_moved {
        package.remove_relationship(part, &id)?;
        package.restore_relationship(part, &id, PATH, &link.target, true)?;
    }
    Ok(())
}

fn book(p: &str, id: &str, kept: &str, link: &BookLink) -> String {
    let id = escape_attribute(id);
    let mut output = format!(
        "<{p}externalBook xmlns:r=\"{}\" r:id=\"{id}\">{kept}",
        ns::REL
    );
    if !link.sheets.is_empty() {
        output.push_str(&format!("<{p}sheetNames>"));
        for sheet in &link.sheets {
            let name = escape_attribute(sheet.name());
            output.push_str(&format!("<{p}sheetName val=\"{name}\"/>"));
        }
        output.push_str(&format!("</{p}sheetNames>"));
    }
    if !link.names.is_empty() {
        output.push_str(&format!("<{p}definedNames>"));
        for own in &link.names {
            let name = escape_attribute(&own.name);
            let refers = escape_attribute(&own.refers);
            let sheet = own.sheet.map(|index| format!(" sheetId=\"{index}\""));
            output.push_str(&format!(
                "<{p}definedName name=\"{name}\" refersTo=\"={refers}\"{}/>",
                sheet.unwrap_or_default()
            ));
        }
        output.push_str(&format!("</{p}definedNames>"));
    }
    let sheets = link.sheets.iter().enumerate();
    let data: String = sheets
        .filter(|(_, sheet)| sheet.has_values())
        .map(|(index, sheet)| data(p, index, sheet))
        .collect();
    if !data.is_empty() {
        output.push_str(&format!("<{p}sheetDataSet>{data}</{p}sheetDataSet>"));
    }
    output.push_str(&format!("</{p}externalBook>"));
    output
}

fn data(p: &str, index: usize, sheet: &LinkedSheet) -> String {
    let mut cells: Vec<_> = sheet.values().collect();
    cells.sort_unstable_by_key(|(cell, _)| *cell);
    let mut output = format!("<{p}sheetData sheetId=\"{index}\">");
    for row in cells.chunk_by(|(a, _), (b, _)| a.row == b.row) {
        output.push_str(&format!("<{p}row r=\"{}\">", row[0].0.row + 1));
        for (cell, value) in row {
            let (kind, text) = match value {
                Value::Number(number) => ("", number.to_string()),
                Value::Bool(flag) => (" t=\"b\"", u8::from(*flag).to_string()),
                Value::Error(kind) => (" t=\"e\"", kind.code().to_owned()),
                Value::Text(text) => {
                    let text = escape_text(&crate::text::encode(text));
                    (" t=\"str\"", text)
                }
                _ => continue,
            };
            output.push_str(&format!(
                "<{p}cell r=\"{cell}\"{kind}><{p}v>{text}</{p}v></{p}cell>"
            ));
        }
        output.push_str(&format!("</{p}row>"));
    }
    output.push_str(&format!("</{p}sheetData>"));
    output
}

/// Записались ли связи так, как их держит книга.
pub(crate) fn is_written(expected: &[Arc<BookLink>], actual: &[Arc<BookLink>]) -> bool {
    let mut pairs = expected.iter().zip(actual);
    expected.len() == actual.len() && pairs.all(|(a, b)| is_same(a, b))
}
