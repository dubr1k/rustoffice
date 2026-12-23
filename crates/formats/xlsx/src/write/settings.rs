//! Параметры, которые определяют смысл серийных дат и пересчёт формул.

use ro_calc::{CalculationMode, Settings};
use ro_codecs::Patch;
use ro_codecs::xml::XmlTree;
use ro_i18n::Phrase;
use ro_opc::ns;

use super::after;
use crate::{XlsxError, read};

pub(super) fn write(
    tree: &XmlTree,
    patch: &mut Patch,
    settings: Settings,
    computed: bool,
) -> Result<(), XlsxError> {
    let source = read::workbook::settings(tree);
    if settings.date_1904 != source.date_1904 {
        calendar(tree, patch, settings.date_1904);
    }

    // Не переписываем эквивалентные исходные атрибуты. В частности,
    // поддержка автоматического расчёта не отменяет режим autoNoTable.
    let mut attributes = Vec::new();
    if settings.mode != source.mode {
        let mode = match settings.mode {
            CalculationMode::Automatic => "auto",
            CalculationMode::Manual => "manual",
        };
        attributes.push(("calcMode", mode.to_owned()));
    }
    if settings.iterate != source.iterate {
        attributes.push(("iterate", u8::from(settings.iterate).to_string()));
    }
    if settings.max_iterations != source.max_iterations {
        attributes.push(("iterateCount", settings.max_iterations.to_string()));
    }
    if settings.max_change != source.max_change {
        if !settings.max_change.is_finite() || settings.max_change < 0.0 {
            return Err(XlsxError::Unsupported(Phrase::new(
                "недопустимый порог остановки итераций",
                "invalid iteration threshold",
            )));
        }
        attributes.push(("iterateDelta", settings.max_change.to_string()));
    }

    // В ручном режиме оставляем пересчёт пользователю. При переходе
    // на него снимаем прежний запрос полного расчёта при открытии.
    if settings.mode == CalculationMode::Automatic && (computed || settings != source) {
        attributes.push(("fullCalcOnLoad", "1".to_owned()));
    } else if settings.mode != source.mode {
        attributes.push(("fullCalcOnLoad", "0".to_owned()));
    }
    if attributes.is_empty() {
        return Ok(());
    }

    if let Some(node) = tree.child(tree.root(), ns::SHEET, "calcPr") {
        for (name, value) in attributes {
            patch.set_attribute(tree, node, name, Some(&value));
        }
    } else {
        let prefix = tree.prefix(tree.root());
        let at = after(
            tree,
            &[
                "sheets",
                "functionGroups",
                "externalReferences",
                "definedNames",
            ],
        );
        // Значения выше — только числа и фиксированные слова режима расчёта.
        let mut xml = format!("<{prefix}calcPr calcId=\"0\"");
        for (name, value) in attributes {
            xml.push_str(&format!(" {name}=\"{value}\""));
        }
        xml.push_str("/>");
        patch.insert(at, xml);
    }
    Ok(())
}

fn calendar(tree: &XmlTree, patch: &mut Patch, date_1904: bool) {
    let value = if date_1904 { "1" } else { "0" };
    match tree.child(tree.root(), ns::SHEET, "workbookPr") {
        Some(node) => patch.set_attribute(tree, node, "date1904", Some(value)),
        None => {
            let at = after(tree, &["fileVersion", "fileSharing"]);
            let prefix = tree.prefix(tree.root());
            patch.insert(at, format!("<{prefix}workbookPr date1904=\"{value}\"/>"));
        }
    }
}
