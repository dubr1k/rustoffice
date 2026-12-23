use ro_calc::{CalculationMode, Settings};
use ro_codecs::xml::XmlTree;
use ro_i18n::Phrase;
use ro_opc::ns;
use ro_sheets::Workbook;

use super::{SheetPart, flag, number};

pub(crate) fn settings(tree: &XmlTree) -> Settings {
    let root = tree.root();
    let mut settings = Settings::default();
    if let Some(node) = tree.child(root, ns::SHEET, "workbookPr") {
        settings.date_1904 = flag(tree, node, "date1904").unwrap_or(false);
    }
    if let Some(node) = tree.child(root, ns::SHEET, "calcPr") {
        if tree.attribute(node, "calcMode").as_deref() == Some("manual") {
            settings.mode = CalculationMode::Manual;
        }
        settings.iterate = flag(tree, node, "iterate").unwrap_or(false);
        if let Some(count) = number(tree, node, "iterateCount") {
            settings.max_iterations = count;
        }
        if let Some(delta) = number(tree, node, "iterateDelta") {
            settings.max_change = delta;
        }
    }
    settings
}

/// Загружает имена. Служебные `_xlnm.` описывают печать и фильтр, в расчёте
/// они не участвуют.
pub(super) fn names(
    tree: &XmlTree,
    sheets: &[SheetPart],
    workbook: &mut Workbook,
    notices: &mut Vec<Phrase>,
) {
    let Some(list) = tree.child(tree.root(), ns::SHEET, "definedNames") else {
        return;
    };
    for node in tree.children_named(list, ns::SHEET, "definedName") {
        let Some(name) = tree.attribute(node, "name") else {
            continue;
        };
        if name.starts_with("_xlnm.") {
            continue;
        }
        let scope = number::<usize>(tree, node, "localSheetId")
            .and_then(|index| sheets.get(index))
            .map(|sheet| sheet.id);
        let text = format!("={}", tree.text(node));
        if workbook.book.define_name(&name, scope, &text).is_err() {
            notices.push(Phrase::new(
                "Часть имён книги не распознана: формулы с ними не пересчитываются",
                "Some defined names were not understood: formulas using them are not recalculated",
            ));
        }
    }
}
