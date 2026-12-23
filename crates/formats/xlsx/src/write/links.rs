//! Запись гиперссылок изменившегося листа. Нетронутые остаются своей исходной
//! записью.

use std::collections::BTreeSet;

use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_sheets::{Hyperlink, LinkTarget};

use super::after;
use super::conditional::within;
use crate::XlsxError;
use crate::read::links::Known;
use crate::text::escape_marks;

const KIND: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(super) fn write(
    package: &mut Package,
    part: &str,
    tree: &XmlTree,
    known: &[Known],
    wanted: &[Hyperlink],
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let root = tree.root();
    let p = tree.prefix(root);
    let mut free = vec![true; known.len()];
    let mut take = |matches: &dyn Fn(&Hyperlink) -> bool| {
        let mut places = known.iter().zip(&free).enumerate();
        let found = places.find(|(_, (known, free))| **free && matches(&known.link));
        let at = found.map(|(at, _)| at)?;
        free[at] = false;
        Some(&known[at])
    };
    let exact: Vec<Option<&Known>> = wanted.iter().map(|own| take(&|link| link == own)).collect();
    let mut items = Vec::new();
    let mut used = BTreeSet::new();
    for (own, exact) in wanted.iter().zip(exact) {
        let same = |link: &Hyperlink| link.target == own.target && link.tip == own.tip;
        if let Some(known) = exact.or_else(|| take(&same)) {
            let mut patch = Patch::new();
            if known.link.range != own.range {
                patch.set_attribute(tree, known.node, "ref", Some(&own.range.to_string()));
            }
            used.extend(known.id.clone());
            items.push(within(tree, known.node, patch)?);
            continue;
        }
        let mut attributes = format!(" ref=\"{}\"", own.range);
        let mut put = |name: &str, value: &str| {
            attributes.push_str(&format!(" {name}=\"{}\"", escape_attribute(value)));
        };
        match &own.target {
            LinkTarget::Place(place) => put("location", place),
            LinkTarget::Address(address) | LinkTarget::Foreign(address) => {
                let place = address.split_once('#');
                let place = place.filter(|(page, place)| !page.is_empty() && !place.is_empty());
                let page = place.map_or(address.as_str(), |(page, _)| page);
                // Одинаковый адрес нескольких ссылок записан один раз.
                let relationships = package.relationships(part)?;
                let found = relationships
                    .into_iter()
                    .find(|known| known.is_kind("hyperlink") && known.target == page);
                let id = match found {
                    Some(known) => known.id,
                    None => package.add_external(part, KIND, page)?,
                };
                put("xmlns:r", RELATIONS);
                put("r:id", &id);
                if let Some((_, place)) = place {
                    put("location", place);
                }
                used.insert(id);
            }
        }
        if !own.tip.is_empty() {
            put("tooltip", &escape_marks(&own.tip));
        }
        items.push(format!("<{p}hyperlink{attributes}/>"));
    }
    // Адрес удалённой ссылки в файле не остаётся.
    for id in known.iter().filter_map(|known| known.id.as_ref()) {
        if used.insert(id.clone()) {
            package.remove_relationship(part, id)?;
        }
    }
    let list = tree.child(root, ns::SHEET, "hyperlinks");
    // Записи, которых чтение не поняло, остаются.
    if let Some(list) = list {
        let strange = tree
            .elements(list)
            .filter(|node| !known.iter().any(|known| known.node == *node));
        items.extend(strange.map(|node| tree.raw(node).to_owned()));
    }
    let body = items.concat();
    match list {
        Some(list) if body.is_empty() => patch.delete(tree.span(list)),
        Some(list) => patch.replace(
            tree.span(list),
            format!("<{p}hyperlinks>{body}</{p}hyperlinks>"),
        ),
        None if !body.is_empty() => {
            let before = [
                "sheetData",
                "sheetCalcPr",
                "sheetProtection",
                "protectedRanges",
                "scenarios",
                "autoFilter",
                "sortState",
                "dataConsolidate",
                "customSheetViews",
                "mergeCells",
                "phoneticPr",
                "conditionalFormatting",
                "dataValidations",
            ];
            let xml = format!("<{p}hyperlinks>{body}</{p}hyperlinks>");
            patch.insert(after(tree, &before), xml);
        }
        None => {}
    }
    Ok(())
}
