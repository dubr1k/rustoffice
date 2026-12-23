//! Чтение связей с другими книгами вместе с сохранёнными значениями.

use std::sync::Arc;

use ro_calc::{BookLink, Cell, ErrorKind, LinkKind, LinkedName, LinkedSheet, Value};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};

use crate::XlsxError;
use crate::read::{flag, number};

/// Связь в книге: идентификатор отношения и её часть.
pub(crate) struct Place {
    pub id: String,
    pub part: Option<String>,
}

/// Связи в том порядке, в каком их считают формулы.
pub(crate) fn places(
    package: &Package,
    main: &str,
    tree: &XmlTree,
) -> Result<Vec<Place>, XlsxError> {
    let Some(list) = tree.child(tree.root(), ns::SHEET, "externalReferences") else {
        return Ok(Vec::new());
    };
    let relationships = package.relationships(main)?;
    let nodes = tree.children_named(list, ns::SHEET, "externalReference");
    let places = nodes.map(|node| {
        let id = tree.attribute_ns(node, ns::REL, "id").unwrap_or_default();
        let known = relationships.iter().find(|known| known.id == id);
        let part = known.map(|known| known.target.clone());
        Place {
            id: id.into_owned(),
            part: part.filter(|part| package.contains(part)),
        }
    });
    Ok(places.collect())
}

pub(crate) fn read(
    package: &Package,
    main: &str,
    tree: &XmlTree,
) -> Result<Vec<Arc<BookLink>>, XlsxError> {
    let places = places(package, main, tree)?.into_iter().enumerate();
    let links = places.map(|(index, place)| {
        let mut link = match place.part {
            Some(part) => link(package, &part)?,
            None => foreign(String::new()),
        };
        link.origin = Some(index);
        Ok(Arc::new(link))
    });
    links.collect()
}

/// Данные другой программы. Номер связи нужен, чтобы не сбить остальные.
fn foreign(target: String) -> BookLink {
    let mut link = BookLink::new(target);
    link.kind = LinkKind::Program;
    link
}

fn link(package: &Package, part: &str) -> Result<BookLink, XlsxError> {
    let tree = &package.xml(part)?;
    let root = tree.root();
    let Some(node) = tree.child(root, ns::SHEET, "externalBook") else {
        let service = tree.elements(root).next().map(|node| {
            let names = ["ddeService", "ddeTopic", "progId"];
            let names = names.iter().filter_map(|name| tree.attribute(node, name));
            names.collect::<Vec<_>>().join(" ")
        });
        return Ok(foreign(service.unwrap_or_default()));
    };
    let id = tree.attribute_ns(node, ns::REL, "id").unwrap_or_default();
    let relationships = package.relationships(part)?;
    let target = relationships.iter().find(|known| known.id == id);
    let mut link = BookLink::new(target.map_or(String::new(), |known| known.target.clone()));
    let children = |list: &str, item: &'static str| {
        let list = tree.child(node, ns::SHEET, list);
        let nodes = list.into_iter();
        nodes.flat_map(move |list| tree.children_named(list, ns::SHEET, item))
    };
    link.sheets = children("sheetNames", "sheetName")
        .map(|node| LinkedSheet::new(&tree.attribute(node, "val").unwrap_or_default()))
        .collect();
    link.names = children("definedNames", "definedName")
        .map(|node| LinkedName {
            name: tree
                .attribute(node, "name")
                .unwrap_or_default()
                .into_owned(),
            sheet: number(tree, node, "sheetId"),
            refers: {
                let text = tree.attribute(node, "refersTo").unwrap_or_default();
                text.trim_start_matches('=').to_owned()
            },
        })
        .collect();
    for data in children("sheetDataSet", "sheetData") {
        let sheet = number::<usize>(tree, data, "sheetId");
        let Some(sheet) = sheet.and_then(|index| link.sheets.get_mut(index)) else {
            continue;
        };
        let values = values(tree, data);
        // Источник не прочитался: пустых значений у него никто не видел.
        let has_failed = flag(tree, data, "refreshError") == Some(true);
        if !(has_failed && values.is_empty()) {
            sheet.set_values(values);
        }
    }
    Ok(link)
}

fn values(tree: &XmlTree, data: NodeId) -> Vec<(Cell, Value)> {
    let rows = tree.children_named(data, ns::SHEET, "row");
    let cells = rows.flat_map(|row| tree.children_named(row, ns::SHEET, "cell"));
    let cells = cells.filter_map(|node| {
        let cell = Cell::parse(&tree.attribute(node, "r")?)?;
        let text = tree.text(tree.child(node, ns::SHEET, "v")?);
        let value = match tree.attribute(node, "t").as_deref() {
            Some("str" | "s" | "inlineStr") => Value::text(crate::text::decode(&text)),
            Some("b") => Value::Bool(matches!(text.trim(), "1" | "true")),
            Some("e") => Value::Error(ErrorKind::parse(text.trim()).unwrap_or(ErrorKind::Value)),
            _ => Value::number(text.trim().parse().ok()?),
        };
        Some((cell, value))
    });
    cells.collect()
}

/// Одинаковы ли связи в файле. Что из них уже читали формулы, файл не хранит.
pub(crate) fn is_same(a: &BookLink, b: &BookLink) -> bool {
    a.target == b.target
        && a.kind == b.kind
        && a.names == b.names
        && a.sheets.len() == b.sheets.len()
        && a.sheets.iter().zip(&b.sheets).all(|(a, b)| {
            a.name() == b.name() && a.has_values() == b.has_values() && a.values().eq(b.values())
        })
}
