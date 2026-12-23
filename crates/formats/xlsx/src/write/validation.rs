//! Запись проверки данных изменившегося листа. Нетронутые правила остаются
//! своей исходной записью.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::ns;
use ro_sheets::{Criterion, Message, Severity, Validation};

use super::after;
use super::conditional::{area, within};
use crate::XlsxError;
use crate::read::conditional::{COMPARISONS, X14};
use crate::read::validation::{Known, QUANTITIES};
use crate::text::escape_marks;

pub(super) fn write(
    tree: &XmlTree,
    known: &[Known],
    wanted: &[Validation],
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let root = tree.root();
    let p = tree.prefix(root);
    let mut free = vec![true; known.len()];
    let mut take = |matches: &dyn Fn(&Known) -> bool| {
        let mut places = known.iter().zip(&free).enumerate();
        let found = places.find(|(_, (known, free))| **free && matches(known));
        let at = found.map(|(at, _)| at)?;
        free[at] = false;
        Some(&known[at])
    };
    let exact: Vec<Option<&Known>> = wanted
        .iter()
        .map(|own| take(&|known| known.validation == *own))
        .collect();
    let mut items = Vec::new();
    for (own, exact) in wanted.iter().zip(exact) {
        // Правило с той же первой ячейкой отличается только записью области.
        let same = |known: &Known| {
            let other = &known.validation;
            let moved = Validation {
                ranges: own.ranges.clone(),
                ..other.clone()
            };
            !known.is_extension && other.corner() == own.corner() && moved == *own
        };
        match exact.or_else(|| take(&same)) {
            // Запись в расширении остаётся на своём месте.
            Some(known) if known.is_extension => {}
            Some(known) => {
                let mut patch = Patch::new();
                if known.validation.ranges != own.ranges {
                    let area = area(&own.ranges);
                    patch.set_attribute(tree, known.node, "sqref", Some(&area));
                }
                items.push(within(tree, known.node, patch)?);
            }
            None => items.push(item(p, own)),
        }
    }
    let mut lists = tree.children_named(root, ns::SHEET, "dataValidations");
    let count = items.len();
    let body: String = items.concat();
    match lists.next() {
        Some(list) if count == 0 => patch.delete(tree.span(list)),
        Some(list) => {
            // Прочие атрибуты перечня, например место окна подсказки, остаются.
            let attributes: String = tree
                .attributes(list)
                .into_iter()
                .filter(|attribute| attribute.local != "count")
                .map(|attribute| &tree.source()[attribute.full_range])
                .collect();
            let xml = format!(
                "<{p}dataValidations{attributes} count=\"{count}\">{body}</{p}dataValidations>"
            );
            patch.replace(tree.span(list), xml);
        }
        None if count > 0 => {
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
            ];
            let xml = format!("<{p}dataValidations count=\"{count}\">{body}</{p}dataValidations>");
            patch.insert(after(tree, &before), xml);
        }
        None => {}
    }
    let gone = known.iter().zip(&free).filter(|(_, free)| **free);
    let gone = gone.filter(|(known, _)| known.is_extension);
    let gone: Vec<NodeId> = gone.map(|(known, _)| known.node).collect();
    extension(tree, &gone, patch);
    Ok(())
}

/// Убирает из расширения правила, которые удалены или записаны заново.
fn extension(tree: &XmlTree, gone: &[NodeId], patch: &mut Patch) {
    if gone.is_empty() {
        return;
    }
    for list in tree.descendants_named(tree.root(), X14, "dataValidations") {
        let own: Vec<NodeId> = tree.elements(list).collect();
        let removed: Vec<NodeId> = own.iter().copied().filter(|n| gone.contains(n)).collect();
        if removed.is_empty() {
            continue;
        }
        if removed.len() == own.len() {
            // Пустой перечень схема запрещает, а пустой `extLst` нет.
            patch.delete(tree.span(tree.parent(list).unwrap_or(list)));
            continue;
        }
        for node in &removed {
            patch.delete(tree.span(*node));
        }
        let count = own.len() - removed.len();
        patch.set_attribute(tree, list, "count", Some(&count.to_string()));
    }
}

fn item(p: &str, own: &Validation) -> String {
    let mut attributes = String::new();
    let mut put = |name: &str, value: &str| {
        attributes.push_str(&format!(" {name}=\"{value}\""));
    };
    let kind = match &own.criterion {
        Criterion::Any => None,
        Criterion::List { .. } => Some("list"),
        Criterion::Formula(_) => Some("custom"),
        Criterion::Limits { quantity, .. } => {
            let mut known = QUANTITIES.iter();
            known
                .find(|(_, known)| known == quantity)
                .map(|(name, _)| *name)
        }
        // Записи без источника такие правила не получают.
        Criterion::Foreign(_) => return String::new(),
    };
    if let Some(kind) = kind {
        put("type", kind);
    }
    match own.severity {
        Severity::Stop => {}
        Severity::Warning => put("errorStyle", "warning"),
        Severity::Information => put("errorStyle", "information"),
    }
    if let Some(mode) = &own.ime_mode {
        put("imeMode", &escape_attribute(mode));
    }
    if let Criterion::Limits { comparison, .. } = &own.criterion {
        let mut known = COMPARISONS.iter();
        if let Some((name, _)) = known.find(|(_, known)| known == comparison) {
            put("operator", name);
        }
    }
    let hides_arrow = matches!(
        own.criterion,
        Criterion::List {
            has_arrow: false,
            ..
        }
    );
    for (name, is_on) in [
        ("allowBlank", own.skips_blank),
        ("showDropDown", hides_arrow),
        ("showInputMessage", own.shows_prompt),
        ("showErrorMessage", own.shows_alert),
    ] {
        if is_on {
            put(name, "1");
        }
    }
    let mut message = |message: &Message, title: &str, text: &str| {
        for (name, value) in [(title, &message.title), (text, &message.text)] {
            if !value.is_empty() {
                put(name, &escape_attribute(&escape_marks(value)));
            }
        }
    };
    message(&own.alert, "errorTitle", "error");
    message(&own.prompt, "promptTitle", "prompt");
    put("sqref", &area(&own.ranges));
    let formulas: String = own
        .criterion
        .formulas()
        .iter()
        .zip(1..)
        .map(|(text, number)| {
            let text = escape_text(text);
            format!("<{p}formula{number}>{text}</{p}formula{number}>")
        })
        .collect();
    format!("<{p}dataValidation{attributes}>{formulas}</{p}dataValidation>")
}
