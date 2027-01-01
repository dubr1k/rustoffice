//! Ограничения на изменение таблицы. В LibreOffice разрешения листа
//! перечислены отдельно от признаков открытых ячеек в стилях.

use ro_codecs::xml::NodeId;
use ro_ledger::Ledger;
use ro_odf::{OdfError, Part, attribute};
use ro_sheets::{BookProtection, SheetProtection, SheetRight};

const RIGHTS: [(SheetRight, &str); 8] = [
    (SheetRight::SelectLocked, "loext:select-protected-cells"),
    (SheetRight::SelectUnlocked, "loext:select-unprotected-cells"),
    (SheetRight::InsertColumns, "loext:insert-columns"),
    (SheetRight::InsertRows, "loext:insert-rows"),
    (SheetRight::DeleteColumns, "loext:delete-columns"),
    (SheetRight::DeleteRows, "loext:delete-rows"),
    (SheetRight::Filter, "loext:use-autofilter"),
    (SheetRight::Pivots, "loext:use-pivot"),
];

fn flag(part: &Part, node: NodeId, name: &str) -> bool {
    matches!(part.attribute(node, name).as_deref(), Some("1" | "true"))
}

fn enabled(part: &Part, node: NodeId, name: &str) -> Result<bool, OdfError> {
    let enabled = flag(part, node, name);
    if enabled
        && part
            .attribute(node, "table:protection-key")
            .is_some_and(|key| !key.is_empty())
    {
        // У XLSX другое представление пароля. Открытая без него копия
        // позволила бы изменить запрет на редактирование.
        return Err(OdfError::TableProtection);
    }
    Ok(enabled)
}

pub(crate) fn book(part: &Part, node: NodeId) -> Result<Option<BookProtection>, OdfError> {
    Ok(enabled(part, node, "table:structure-protected")?.then(BookProtection::default))
}

pub(crate) fn sheet(part: &Part, node: NodeId) -> Result<Option<SheetProtection>, OdfError> {
    if !enabled(part, node, "table:protected")? {
        return Ok(None);
    }
    let rights = match part.child(node, "loext:table-protection") {
        None => SheetProtection::usual_rights(),
        Some(settings) => RIGHTS
            .into_iter()
            .filter_map(|(right, name)| flag(part, settings, name).then_some(right))
            .collect(),
    };
    Ok(Some(SheetProtection { rights, lock: None }))
}

/// Отклоняем несовместимый пароль и права, которые Calc не запишет.
pub(crate) fn check(ledger: &Ledger) -> Result<(), OdfError> {
    if ledger
        .protection
        .as_ref()
        .is_some_and(|book| book.lock.is_some())
    {
        return Err(OdfError::TableProtection);
    }
    for own in ledger
        .sheets
        .iter()
        .filter_map(|sheet| sheet.extras.protection.as_ref())
    {
        let known = |right: &SheetRight| RIGHTS.iter().any(|(own, _)| own == right);
        if own.lock.is_some() || !own.rights.iter().all(known) {
            return Err(OdfError::TableProtection);
        }
    }
    Ok(())
}

pub(crate) fn write(own: &SheetProtection) -> String {
    let mut text = String::from("<loext:table-protection");
    for (right, name) in RIGHTS {
        if own.rights.contains(&right) {
            text += &attribute(name, "true");
        }
    }
    text + "/>"
}
