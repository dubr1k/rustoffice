//! Колонтитулы слайдов.

use ro_odraw::Record;

use super::named;
use crate::ids;

/// Что показывать внизу слайда.
#[derive(Debug, Clone, Default)]
pub(super) struct Footer {
    /// Дата, которую ввёл человек.
    pub date: Option<String>,
    /// Дата обновляется сама.
    pub automatic: Option<u8>,
    pub has_number: bool,
    pub text: Option<String>,
}

/// Общие колонтитулы слайдов документа.
pub(super) fn of_document(document: &Record) -> Footer {
    find(document, 3).unwrap_or_default()
}

/// Собственные колонтитулы слайда.
pub(super) fn of_slide(slide: &Record) -> Option<Footer> {
    find(slide, 0)
}

fn find(record: &Record, instance: u16) -> Option<Footer> {
    let mut own = record.children();
    let own = own.find(|own| own.kind == ids::FOOTERS && own.instance == instance)?;
    let mut input = own.child(ids::FOOTERS_ATOM)?.input();
    let format = input.u16()?;
    let flags = input.u16()?;
    let has = |bit: u16| flags >> bit & 1 != 0;
    Some(Footer {
        date: named(&own, 0).filter(|_| has(0) && has(2)),
        automatic: (has(0) && has(1) && !has(2)).then_some(u8::try_from(format).unwrap_or(255)),
        has_number: has(3),
        text: named(&own, 2).filter(|_| has(5)),
    })
}
