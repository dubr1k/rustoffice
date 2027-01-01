//! Чтение книги Excel 97–2003.

mod cells;
mod chart;
mod checks;
mod draw;
mod filter;
mod format;
mod globals;
mod page;
mod rules;
mod scenarios;
mod sheet;
mod tree;

use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::bytes::Bytes;
use ro_compound::Storage;
use ro_encryption::Password;
use ro_i18n::Phrase;
use ro_ledger::Ledger;

use crate::lost::{Loss, Lost};
use crate::record::Records;
use crate::{XlsError, ids, lock};
use globals::{Globals, SheetKind};
pub(crate) use rules::origin;

/// Поток книги: современный и тот, что писал Excel 95.
const STREAMS: [&str; 2] = ["Workbook", "Book"];
pub(crate) const MACROS: &str = "_VBA_PROJECT_CUR";
/// Версия записей Excel 97–2003.
const BIFF8: u16 = 0x0600;

pub fn is_xls(root: &Storage) -> bool {
    STREAMS.iter().any(|name| root.stream(name).is_some())
}

/// Прочитанная книга.
#[derive(Debug)]
pub struct Reading {
    pub ledger: Ledger,
    /// Что не перенесено.
    pub notices: Vec<Phrase>,
    /// Обнаружены объекты, которые не переносятся в рабочую модель.
    pub has_active_content: bool,
    pub lost_protection: bool,
    /// Пароль, которым книга была защищена.
    pub password: Option<Password>,
    /// Проект VBA, если он есть.
    pub macros: Option<Arc<ro_macros::Project>>,
    /// Отдельный лист макросов Excel 4.0 не входит в проект VBA.
    pub has_macro_sheet: bool,
}

/// Читает книгу. Для защищённой пробует пароли по очереди.
pub fn read(root: &Storage, passwords: &[Password]) -> Result<Reading, XlsError> {
    let stream = STREAMS.iter().find_map(|name| root.stream(name));
    let stream = stream.ok_or(XlsError::NotXls)?;
    check(stream)?;
    let revealed = lock::unlock(stream, passwords)?;
    let (stream, password): (&[u8], _) = match &revealed {
        Some((stream, password)) => (stream, password.clone()),
        None => (stream, None),
    };
    let mut lost = Lost::default();
    let macros = root
        .storage(MACROS)
        .map(|project| Arc::new(ro_vba::from_storage(project, &Limits::default())));
    let mut ledger = Ledger {
        properties: ro_compound::properties(root),
        ..Ledger::default()
    };
    let mut globals = Globals::read(stream, &mut ledger, &mut lost)?;
    let bounds = std::mem::take(&mut globals.sheets);
    // Листы макросов в общую модель не входят, поэтому номера расходятся.
    let mut next = 0;
    let places: Vec<Option<usize>> = bounds
        .iter()
        .map(|bound| {
            (bound.kind != SheetKind::Macros).then(|| {
                next += 1;
                next - 1
            })
        })
        .collect();
    globals.finish_names(&places, &mut ledger, &mut lost);
    let mut count = 0;
    for (bound, place) in bounds.iter().zip(&places) {
        let Some(index) = *place else {
            lost.add(Loss::MacroSheet);
            continue;
        };
        let sheet = sheet::read(stream, bound, index, &globals, &mut count, &mut lost)?;
        ledger.sheets.push(sheet);
        ledger.iteration = ledger.iteration.or(sheet::iteration(stream, bound));
    }
    if ledger.sheets.is_empty() {
        return Err(XlsError::NotXls);
    }
    let active = places.get(globals.active).copied().flatten();
    ledger.active = active.unwrap_or(0);
    ledger.fit_names();
    Ok(Reading {
        ledger,
        has_active_content: lost.contains(Loss::Control),
        lost_protection: lost.contains(Loss::Protection),
        notices: lost.phrases(),
        has_macro_sheet: places.iter().any(Option::is_none),
        password,
        macros,
    })
}

fn check(stream: &[u8]) -> Result<(), XlsError> {
    let mut records = Records::new(stream, 0);
    let first = records.next().ok_or(XlsError::NotXls)?;
    let version = Bytes::new(&first.data).u16();
    match (first.id, version) {
        (ids::BOF, Some(BIFF8)) => Ok(()),
        // Номер первой записи у прежних версий отличается старшим байтом.
        (id, _) if id & 0xFF == 0x09 => Err(XlsError::Old),
        _ => Err(XlsError::NotXls),
    }
}
