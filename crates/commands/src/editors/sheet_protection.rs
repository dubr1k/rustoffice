//! Защита листа и структуры книги для CLI и MCP.

use ro_calc::SheetId;
use ro_documents::lock;
use ro_i18n::Language;
use ro_sheets::{Owner, SheetProtection, Workbook};
use serde_json::{Value, json};

use super::message;
use super::sheet_list::named;
use crate::scratch::Scratch;
use crate::sheet_right::AllowedAction;
use crate::{Change, CommandError, Edit, Item};

fn allowed(own: &SheetProtection) -> Vec<AllowedAction> {
    let rights = own.rights.iter().copied();
    rights.filter_map(AllowedAction::of).collect()
}

/// Защита листа для оглавления книги.
pub(super) fn details(book: &Workbook, sheet: SheetId) -> Option<Value> {
    let own = book.protection(sheet)?;
    Some(json!({"allowed": allowed(own), "password": own.lock.is_some()}))
}

/// Защита структуры книги.
pub(super) fn describe(book: &Workbook) -> Option<Item> {
    let own = book.protection.as_ref()?;
    let item = Item::new("protection", "protection", String::new());
    Some(item.with("password", own.lock.is_some()))
}

fn state(book: &Workbook, sheet: Option<SheetId>, language: Language) -> String {
    let Some(sheet) = sheet else {
        return match book.protection {
            Some(_) => language.pick("структура защищена", "structure is protected"),
            None => language.pick("без защиты", "not protected"),
        }
        .to_owned();
    };
    let Some(own) = book.protection(sheet) else {
        return language.pick("без защиты", "not protected").to_owned();
    };
    let title = language.pick("лист защищён", "sheet is protected");
    let rights = own.rights.iter().map(|own| own.label().get(language));
    let rights: Vec<&str> = rights.collect();
    match rights.is_empty() {
        true => title.to_owned(),
        false => {
            let allowed = language.pick("разрешено", "allowed");
            format!("{title}, {allowed}: {}", rights.join(", "))
        }
    }
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let at = match edit {
        Edit::ProtectSheet { at, .. } | Edit::UnprotectSheet { at, .. } => Some(at),
        _ => None,
    };
    let sheet = at.map(|at| named(book, at)).transpose()?;
    let before = state(book, sheet, language);
    let sealed = |password: &Option<String>| {
        let password = password.as_deref().unwrap_or_default();
        lock(Owner::Excel, password).map_err(|error| message(&error))
    };
    let done = match (edit, sheet) {
        (
            Edit::ProtectSheet {
                allow, password, ..
            },
            Some(sheet),
        ) => {
            let rights = match allow {
                Some(list) => list.iter().filter_map(|own| own.right()).collect(),
                None => SheetProtection::usual_rights(),
            };
            let lock = sealed(password)?;
            book.protect_sheet(sheet, SheetProtection { rights, lock })
        }
        (Edit::UnprotectSheet { password, .. }, Some(sheet)) => {
            book.unprotect_sheet(sheet, password.as_deref().unwrap_or_default())
        }
        (Edit::ProtectStructure { password }, _) => book.protect_structure(sealed(password)?),
        (Edit::UnprotectStructure { password }, _) => {
            book.unprotect_structure(password.as_deref().unwrap_or_default())
        }
        _ => return Ok(Vec::new()),
    };
    scratch.commit(done.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.map_or_else(|| "protection".to_owned(), Clone::clone),
        before,
        after: state(scratch.model(), sheet, language),
        ..Change::default()
    }])
}
