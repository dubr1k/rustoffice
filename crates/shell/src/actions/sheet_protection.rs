//! Защита ячеек, листа и структуры книги.

use std::collections::BTreeSet;

use ro_documents::DocumentError;
use ro_i18n::Phrase;
use ro_sheets::{
    EditError, Lock, Owner, SheetProtection, SheetRight, SheetsSession, SheetsTransaction,
};

#[derive(Debug, Clone, PartialEq)]
pub enum ProtectionAction {
    /// Закрывает выделенные ячейки или открывает их.
    Lock(bool),
    HideFormulas(bool),
    /// Разрешения и пароль, пустой пароль снимет любой.
    Protect(BTreeSet<SheetRight>, String),
    Unprotect(String),
    ProtectStructure(String),
    UnprotectStructure(String),
}

fn lock(password: &str) -> Result<Option<Lock>, EditError> {
    ro_documents::lock(Owner::Excel, password).map_err(|error| match error {
        DocumentError::Unsupported(reason) => EditError::Rule(reason),
        _ => EditError::Rule(Phrase::new(
            "пароль не принят",
            "the password was not accepted",
        )),
    })
}

pub(super) fn transaction(
    session: &SheetsSession,
    action: &ProtectionAction,
) -> Result<SheetsTransaction, EditError> {
    let (book, selection) = (session.model(), session.selection());
    let sheet = selection.sheet;
    match action {
        ProtectionAction::Lock(is_on) => {
            book.restyle(selection, |format| format.is_locked = *is_on)
        }
        ProtectionAction::HideFormulas(is_on) => {
            book.restyle(selection, |format| format.hides_formula = *is_on)
        }
        ProtectionAction::Protect(rights, password) => {
            let protection = SheetProtection {
                rights: rights.clone(),
                lock: lock(password)?,
            };
            book.protect_sheet(sheet, protection)
        }
        ProtectionAction::Unprotect(password) => book.unprotect_sheet(sheet, password),
        ProtectionAction::ProtectStructure(password) => book.protect_structure(lock(password)?),
        ProtectionAction::UnprotectStructure(password) => book.unprotect_structure(password),
    }
}
