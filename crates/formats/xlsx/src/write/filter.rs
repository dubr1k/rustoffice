//! Автофильтр, его флаг на листе и локальное скрытое имя в книге.

use std::collections::BTreeSet;

use ro_calc::datetime::Date;
use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_text};
use ro_opc::ns;
use ro_sheets::{ColumnFilter, DateGroup, Join, RowFilter, Test, Workbook};

use super::after;
use crate::read::filter::{NAME, names, reference};
use crate::read::filter_rule::RELATIONS;
use crate::{XlsxFile, text};

pub(super) fn write(
    tree: &XmlTree,
    filter: Option<&RowFilter>,
    patch: &mut Patch,
    workbook: &Workbook,
    sheet: ro_calc::SheetId,
) {
    let root = tree.root();
    let p = tree.prefix(root);
    let mode = filter.map(|_| "1");
    if let Some(node) = tree.child(root, ns::SHEET, "sheetPr") {
        patch.set_attribute(tree, node, "filterMode", mode);
    } else if mode.is_some() {
        patch.insert(
            tree.open_tag(root).end,
            format!(r#"<{p}sheetPr filterMode="1"/>"#),
        );
    }
    let xml = filter.map(|filter| {
        let range = filter.range;
        let mut xml = String::new();
        for (column, own) in &filter.columns {
            let id = column - range.start.column;
            let level = workbook.filter_level(sheet, range, *column, own);
            let body = match own {
                ColumnFilter::Values { list, group } => {
                    let days = crate::filter_dates::days(workbook, sheet, range, *column, own);
                    values(p, list, *group, days)
                }
                own => condition(p, own, level),
            };
            xml.push_str(&format!(
                r#"<{p}filterColumn colId="{id}">{body}</{p}filterColumn>"#
            ));
        }
        (range.to_string(), xml)
    });
    if let Some(node) = tree.child(root, ns::SHEET, "autoFilter") {
        if let Some((range, body)) = xml {
            // Сохраняем исходный тег с xr:uid и объявлениями пространств имён.
            if let Some(inner) = tree.inner(node) {
                patch.set_attribute(tree, node, "ref", Some(&range));
                patch.replace(inner, body);
            } else {
                patch.replace(
                    tree.span(node),
                    format!(r#"<{p}autoFilter ref="{range}">{body}</{p}autoFilter>"#),
                );
            }
        } else {
            patch.delete(tree.span(node));
        }
    } else if let Some((range, body)) = xml {
        let xml = format!(r#"<{p}autoFilter ref="{range}">{body}</{p}autoFilter>"#);
        let place = after(
            tree,
            &[
                "sheetData",
                "sheetCalcPr",
                "sheetProtection",
                "protectedRanges",
                "scenarios",
            ],
        );
        patch.insert(place, xml);
    }
}

/// Перечень значений, дней или периодов.
fn values(
    p: &str,
    list: &BTreeSet<String>,
    group: Option<DateGroup>,
    days: Option<Vec<Date>>,
) -> String {
    let mut xml = format!("<{p}filters>");
    match (group, days) {
        (Some(group), _) => {
            for value in list {
                crate::filter_dates::write_period(&mut xml, p, group, value);
            }
        }
        (None, Some(days)) => {
            for day in days {
                let Date { year, month, day } = day;
                xml.push_str(&format!(
                    r#"<{p}dateGroupItem year="{year}" month="{month}" day="{day}" dateTimeGrouping="day"/>"#
                ));
            }
        }
        (None, None) => {
            for value in list {
                xml.push_str(&format!(r#"<{p}filter val="{}"/>"#, attribute(value)));
            }
        }
    }
    xml.push_str(&format!("</{p}filters>"));
    xml
}

fn attribute(value: &str) -> String {
    text::encode(value).replace('"', "&quot;")
}

/// `level` — граница первых строк или среднее. Excel записывает его рядом.
fn condition(p: &str, own: &ColumnFilter, level: Option<f64>) -> String {
    let level = |name: &str| {
        level
            .map(|level| format!(r#" {name}="{level}""#))
            .unwrap_or_default()
    };
    match own {
        ColumnFilter::Values { .. } => String::new(),
        ColumnFilter::Tests { first, second } => {
            let test = |test: &Test| {
                let mut names = RELATIONS.iter();
                let name = names.find(|(relation, _)| *relation == test.relation);
                let name = name.map_or("equal", |(_, name)| name);
                let operator = match name {
                    "equal" => String::new(),
                    name => format!(r#" operator="{name}""#),
                };
                let value = attribute(&test.operand);
                format!(r#"<{p}customFilter{operator} val="{value}"/>"#)
            };
            let and = match second {
                Some((Join::And, _)) => r#" and="1""#,
                _ => "",
            };
            let second = second.as_ref().map(|(_, second)| test(second));
            let (first, second) = (test(first), second.unwrap_or_default());
            format!("<{p}customFilters{and}>{first}{second}</{p}customFilters>")
        }
        ColumnFilter::Top(top) => {
            let side = if top.is_bottom { r#" top="0""# } else { "" };
            let percent = if top.is_percent {
                r#" percent="1""#
            } else {
                ""
            };
            let (count, level) = (top.count, level("filterVal"));
            format!(r#"<{p}top10{side}{percent} val="{count}"{level}/>"#)
        }
        ColumnFilter::Average { is_above } => {
            let kind = if *is_above {
                "aboveAverage"
            } else {
                "belowAverage"
            };
            format!(r#"<{p}dynamicFilter type="{kind}"{}/>"#, level("val"))
        }
        ColumnFilter::Quarter(quarter) => format!(r#"<{p}dynamicFilter type="Q{quarter}"/>"#),
        ColumnFilter::Blank => format!(r#"<{p}filters blank="1"/>"#),
    }
}

pub(super) fn write_names(
    file: &XlsxFile,
    workbook: &Workbook,
    tree: &XmlTree,
    patch: &mut Patch,
    added: &mut String,
) {
    let p = tree.prefix(tree.root());
    for (index, sheet) in file.sheets.iter().enumerate() {
        let Some(layout) = workbook.layout(sheet.id) else {
            continue;
        };
        if !sheet.rewrite_filter
            && layout.filter.as_ref().map(|f| f.range) == sheet.filter.as_ref().map(|f| f.range)
        {
            continue;
        }
        if let Some(node) = names(tree, index).next() {
            patch.delete(tree.span(node));
        }
        if let Some(filter) = &layout.filter {
            let body = escape_text(&reference(&sheet.name, filter.range));
            added.push_str(&format!(r#"<{p}definedName name="{NAME}" localSheetId="{index}" hidden="1">{body}</{p}definedName>"#));
        }
    }
}
