//! Проверка данных: `dataValidations` и её продолжение Excel 2010, куда
//! попадают списки с другого листа.

use ro_calc::Range;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::ns;
use ro_sheets::{Comparison, Criterion, Message, Quantity, Severity, Validation, rewrite_formula};

use super::conditional::{COMPARISONS, X14};
use super::flag;
use crate::text::decode;

pub(crate) const QUANTITIES: [(&str, Quantity); 5] = [
    ("whole", Quantity::Whole),
    ("decimal", Quantity::Decimal),
    ("date", Quantity::Date),
    ("time", Quantity::Time),
    ("textLength", Quantity::Length),
];

/// Правило и его запись в файле.
pub(crate) struct Known {
    pub node: NodeId,
    pub validation: Validation,
    /// Записано в расширении листа.
    pub is_extension: bool,
}

/// Правила листа: сначала основные, затем из расширения.
pub(crate) fn read(tree: &XmlTree) -> Vec<Known> {
    let root = tree.root();
    let mut output = Vec::new();
    for list in tree.children_named(root, ns::SHEET, "dataValidations") {
        for node in tree.children_named(list, ns::SHEET, "dataValidation") {
            let area = tree.attribute(node, "sqref").unwrap_or_default();
            output.push(Known {
                node,
                validation: validation(tree, node, &area),
                is_extension: false,
            });
        }
    }
    for node in tree.descendants_named(root, X14, "dataValidation") {
        let mut children = tree.elements(node);
        let area = children.find(|child| tree.local_name(*child) == "sqref");
        let area = area.map(|area| tree.text(area)).unwrap_or_default();
        output.push(Known {
            node,
            validation: validation(tree, node, &area),
            is_extension: true,
        });
    }
    // Правило без разобранной области ни к одной ячейке не относится.
    output.retain(|known| !known.validation.ranges.is_empty());
    output
}

pub(crate) fn notices(known: &[Known], notices: &mut Vec<Phrase>) {
    if known.iter().any(|known| known.validation.is_foreign()) {
        notices.push(Phrase::new(
            "Часть проверок данных сохраняется, но ввод по ним не ограничивается",
            "Some data validations are preserved but not enforced on input",
        ));
    }
}

fn validation(tree: &XmlTree, node: NodeId, area: &str) -> Validation {
    let on = |name: &str| flag(tree, node, name) == Some(true);
    let text = |name: &str| {
        let value = tree.attribute(node, name).unwrap_or_default();
        decode(&value).into_owned()
    };
    let ranges = area.split_whitespace().filter_map(Range::parse).collect();
    let criterion = criterion(tree, node).unwrap_or_else(|| {
        let name = tree.attribute(node, "type").unwrap_or_default();
        Criterion::Foreign(name.into_owned())
    });
    Validation {
        ranges,
        criterion,
        skips_blank: on("allowBlank"),
        prompt: Message {
            title: text("promptTitle"),
            text: text("prompt"),
        },
        shows_prompt: on("showInputMessage"),
        alert: Message {
            title: text("errorTitle"),
            text: text("error"),
        },
        severity: match tree.attribute(node, "errorStyle").as_deref() {
            Some("warning") => Severity::Warning,
            Some("information") => Severity::Information,
            _ => Severity::Stop,
        },
        shows_alert: on("showErrorMessage"),
        ime_mode: tree
            .attribute(node, "imeMode")
            .map(|mode| mode.into_owned()),
    }
}

fn criterion(tree: &XmlTree, node: NodeId) -> Option<Criterion> {
    let kind = tree.attribute(node, "type");
    let kind = kind.as_deref().unwrap_or("none");
    let formula = |name: &str| {
        let mut children = tree.elements(node);
        let found = children.find(|child| tree.local_name(*child) == name)?;
        // В расширении формула лежит ещё глубже, в `xm:f`.
        let inner = tree.elements(found).next().unwrap_or(found);
        let text = tree.text(inner).trim().trim_start_matches('=').to_owned();
        // Формула, которую движок не читает, сохраняется вместе с правилом.
        rewrite_formula(&text, None, &[]).is_some().then_some(text)
    };
    match kind {
        "none" => return Some(Criterion::Any),
        "list" => {
            return Some(Criterion::List {
                source: formula("formula1")?,
                has_arrow: flag(tree, node, "showDropDown") != Some(true),
            });
        }
        "custom" => return Some(Criterion::Formula(formula("formula1")?)),
        _ => {}
    }
    let (_, quantity) = QUANTITIES.iter().find(|(name, _)| *name == kind)?;
    let operator = tree.attribute(node, "operator");
    let comparison = match operator.as_deref() {
        Some(name) => COMPARISONS.iter().find(|(known, _)| *known == name)?.1,
        None => Comparison::Between,
    };
    let second = match comparison.is_pair() {
        true => Some(formula("formula2")?),
        false => None,
    };
    Some(Criterion::Limits {
        quantity: *quantity,
        comparison,
        first: formula("formula1")?,
        second,
    })
}
