//! Отбор сводных, которые Excel построил по модели: члены иерархий, условия,
//! срезы и временные шкалы.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_sheets::PivotCube;

use super::number;
use super::slicers::SlicerCache;
use crate::XlsxError;
use crate::text::decode;

/// Временная шкала: поле, сводные и выбран ли отрезок. Шкала без отрезка
/// ничего не отбирает.
pub(super) struct Timeline {
    field: String,
    pivots: Vec<(u32, String)>,
    pub is_active: bool,
}

impl Timeline {
    pub fn is_for(&self, tab: Option<u32>, pivot: &str) -> bool {
        let mut own = self.pivots.iter();
        own.any(|(home, name)| Some(*home) == tab && name.to_lowercase() == pivot.to_lowercase())
    }
}

pub(super) fn timelines(package: &Package) -> Result<Vec<Timeline>, XlsxError> {
    let is_cache = |name: &&str| name.starts_with("xl/timelineCaches/") && name.ends_with(".xml");
    let mut output = Vec::new();
    for part in package.part_names().filter(is_cache) {
        output.push(timeline(&package.xml(part)?));
    }
    Ok(output)
}

fn timeline(tree: &XmlTree) -> Timeline {
    let named = |name: &'static str| {
        let nodes = tree.descendants(tree.root());
        nodes.filter(move |node| tree.local_name(*node) == name)
    };
    let pivots = named("pivotTable")
        .filter_map(|node| Some((number(tree, node, "tabId")?, text(tree, node, "name"))));
    Timeline {
        field: text(tree, tree.root(), "sourceName"),
        pivots: pivots.collect(),
        is_active: named("selection").next().is_some(),
    }
}

/// Отбор сводной по кубу: выбранные члены иерархий и условия.
pub(super) fn read(
    tree: &XmlTree,
    cache: &XmlTree,
    slicers: &[&SlicerCache],
    timelines: &[&Timeline],
) -> Option<PivotCube> {
    let root = cache.root();
    let hierarchies = cache.child(root, ns::SHEET, "cacheHierarchies")?;
    let names: Vec<String> = cache
        .elements(hierarchies)
        .map(|own| text(cache, own, "uniqueName"))
        .collect();
    let fields: Vec<String> = cache
        .child(root, ns::SHEET, "cacheFields")
        .into_iter()
        .flat_map(|own| cache.elements(own))
        .map(|own| text(cache, own, "name"))
        .collect();
    let field = |hierarchy: &str| {
        let start = format!("{hierarchy}.");
        fields.iter().position(|own| own.starts_with(&start))
    };
    let list = |name: &str| {
        let own = tree.child(tree.root(), ns::SHEET, name).into_iter();
        own.flat_map(|own| tree.elements(own)).collect::<Vec<_>>()
    };
    let mut output = PivotCube::default();
    for (at, node) in list("pivotHierarchies").into_iter().enumerate() {
        let chosen = tree.child(node, ns::SHEET, "members").into_iter();
        let chosen = chosen.flat_map(|own| tree.elements(own));
        let chosen = keys(chosen.map(|own| text(tree, own, "name")));
        let field = names.get(at).and_then(|own| field(own));
        if let Some(field) = field.filter(|_| !chosen.is_empty()) {
            output.members.push((field, chosen));
        }
    }
    for node in list("pageFields") {
        let at = number::<usize>(tree, node, "fld");
        let chosen = keys([text(tree, node, "name")]);
        if let Some(at) = at.filter(|_| !chosen.is_empty()) {
            add(&mut output, at, chosen);
        }
    }
    // Отбор полей строк и столбцов сводная не повторяет, он записан в срезе.
    for slicer in slicers {
        let chosen = keys(slicer.chosen.iter().cloned());
        if chosen.is_empty() {
            continue;
        }
        match field(&slicer.field) {
            Some(at) => add(&mut output, at, chosen),
            None => output.has_unknown = true,
        }
    }
    // Мера условия названа номером иерархии, а не номером значения.
    let values: Vec<Option<&String>> = list("dataFields")
        .into_iter()
        .map(|own| fields.get(number::<usize>(tree, own, "fld")?))
        .collect();
    let measure = |hierarchy: usize| {
        let wanted = names.get(hierarchy)?;
        values.iter().position(|own| *own == Some(wanted))
    };
    // Условие убранного поля Excel хранит, но не применяет. Вне строк, столбцов
    // и фильтра поле отбирает только шкала с выбранным отрезком.
    let mut live: Vec<usize> = list("pageFields")
        .into_iter()
        .filter_map(|own| number(tree, own, "fld"))
        .collect();
    for name in ["rowFields", "colFields"] {
        let own = list(name).into_iter();
        live.extend(own.filter_map(|own| number::<usize>(tree, own, "x")));
    }
    let active = timelines.iter().filter(|own| own.is_active);
    live.extend(active.filter_map(|own| field(&own.field)));
    match crate::pivot_rules::of_cube(tree, |field| live.contains(&field), measure) {
        Some(rules) => output.rules = rules,
        None => output.has_unknown = true,
    }
    Some(output)
}

fn add(output: &mut PivotCube, field: usize, chosen: Vec<String>) {
    if !output.members.iter().any(|(own, _)| *own == field) {
        output.members.push((field, chosen));
    }
}

fn text(tree: &XmlTree, node: NodeId, name: &str) -> String {
    let own = tree.attribute(node, name).unwrap_or_default();
    decode(&own).into_owned()
}

/// Ключи членов: `[Продажи].[Город].&[Омск]`. У члена «Все» ключа нет.
fn keys(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let key = |name: String| {
        let (_, key) = name.rsplit_once(".&[")?;
        Some(key.strip_suffix(']')?.replace("]]", "]"))
    };
    names.into_iter().filter_map(key).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use ro_codecs::Limits;

    use super::*;

    fn parse(text: &str) -> XmlTree {
        XmlTree::parse("часть", text.as_bytes(), &Limits::default()).expect("XML")
    }

    fn cache() -> XmlTree {
        parse(&format!(
            r#"<pivotCacheDefinition xmlns="{}"><cacheFields>
                <cacheField name="[T].[City].[City]"/><cacheField name="[T].[Day].[Day]"/>
            </cacheFields><cacheHierarchies>
                <cacheHierarchy uniqueName="[T].[City]"/><cacheHierarchy uniqueName="[T].[Day]"/>
            </cacheHierarchies></pivotCacheDefinition>"#,
            ns::SHEET
        ))
    }

    fn slicer(field: &str) -> SlicerCache {
        SlicerCache {
            relation: String::new(),
            part: String::new(),
            name: String::new(),
            field: field.to_owned(),
            pivots: Vec::new(),
            items: HashMap::new(),
            chosen: vec!["[T].[City].&[Omsk]".to_owned()],
            is_plain: false,
        }
    }

    #[test]
    fn empty_totals_stay_empty_in_a_cube() {
        let caption = |text: &str, is_cube| {
            let tree = parse(&format!("<pivotTableDefinition {text}/>"));
            super::super::pivots::blank_caption(&tree, is_cube)
        };
        let hidden = r#"showMissing="0" missingCaption="нет""#;
        assert_eq!(caption(hidden, false).as_deref(), Some("0"));
        assert_eq!(caption(hidden, true), None);
        let own = r#"missingCaption="нет""#;
        assert_eq!(caption(own, true).as_deref(), Some("нет"));
    }

    /// Поле строк отобрано срезом, в самой сводной об этом ничего нет.
    #[test]
    fn slicers_filter_the_axes() {
        let tree = parse(&format!(r#"<pivotTableDefinition xmlns="{}"/>"#, ns::SHEET));
        let own = read(&tree, &cache(), &[&slicer("[T].[City]")], &[]).expect("куб");
        assert_eq!(own.members, [(0, vec!["Omsk".to_owned()])]);
        assert!(!own.has_unknown);
        let own = read(&tree, &cache(), &[&slicer("[T].[Street]")], &[]).expect("куб");
        assert!(own.members.is_empty() && own.has_unknown);
    }

    /// Условие поля вне макета действует, только пока на шкале выбран отрезок.
    #[test]
    fn rules_of_removed_fields_do_not_filter() {
        let pivot = |rows: &str| {
            parse(&format!(
                r#"<pivotTableDefinition xmlns="{}">{rows}<filters>
                    <filter fld="1" type="dateBetween" id="1">
                    <autoFilter ref="A1"><filterColumn colId="0"><customFilters and="1">
                    <customFilter operator="greaterThanOrEqual" val="45200"/>
                    <customFilter operator="lessThanOrEqual" val="45230"/>
                    </customFilters></filterColumn></autoFilter></filter>
                    <filter fld="0" type="count" id="2" iMeasureHier="9"><autoFilter ref="A1">
                    <filterColumn colId="0"><top10 val="10" filterVal="10"/></filterColumn>
                    </autoFilter></filter></filters></pivotTableDefinition>"#,
                ns::SHEET
            ))
        };
        let scale = |state: &str| {
            timeline(&parse(&format!(
                r#"<timelineCacheDefinition sourceName="[T].[Day]"><pivotTables>
                    <pivotTable tabId="3" name="Итог"/></pivotTables>{state}</timelineCacheDefinition>"#
            )))
        };
        let idle = scale("<state/>");
        let active = scale(r#"<state><selection startDate="x"/></state>"#);
        assert!(idle.is_for(Some(3), "итог") && !idle.is_for(Some(1), "Итог"));
        let day = r#"<rowFields count="1"><field x="1"/></rowFields>"#;
        for (rows, known, rules) in [("", &idle, 0), ("", &active, 1), (day, &idle, 1)] {
            let found = read(&pivot(rows), &cache(), &[], &[known]).expect("куб");
            assert_eq!((found.rules.len(), found.has_unknown), (rules, false));
        }
        // Мера условия в сводной не стоит: для поля на строках это препятствие.
        let city = r#"<rowFields count="1"><field x="0"/></rowFields>"#;
        assert!(
            read(&pivot(city), &cache(), &[], &[])
                .expect("куб")
                .has_unknown
        );
    }
}
