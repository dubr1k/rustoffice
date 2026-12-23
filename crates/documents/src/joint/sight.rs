//! Места участников: где стоит курсор и что выделено.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ro_calc::{MAX_COLUMNS, MAX_ROWS};
use ro_session::{Concurrent, Lane, Session};
use serde::de::DeserializeOwned;

use super::each;
use super::parcel::{pack, unpack};
use crate::OpenDocument;

/// Место занимает десятки байт, больше бывает у многих выделенных фигур.
const MAX_BYTES: usize = 64 * 1024;
/// Больше абзацев и байт в абзаце не бывает, а сложение не переполнится.
const MAX_PLACE: usize = 1 << 31;

/// Своё место для других участников.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    /// К какому числу общих записей относится место.
    pub base: u64,
    /// `None` — показывать нечего: например, человек правит колонтитул.
    pub place: Option<Vec<u8>>,
}

/// Проверяет место, которое прислала чужая программа.
fn read<S: DeserializeOwned>(bytes: Option<&[u8]>, is_valid: impl Fn(&S) -> bool) -> Option<S> {
    let bytes = bytes.filter(|bytes| bytes.len() <= MAX_BYTES)?;
    unpack(bytes).filter(is_valid)
}

fn put<M: Concurrent>(
    session: &mut Session<M>,
    guest: Lane,
    base: u64,
    place: Option<M::Selection>,
) {
    let place = AssertUnwindSafe(|| session.place_guest(guest, base, place));
    // Документ при этом не меняется, а место участник пришлёт снова.
    let _ = catch_unwind(place);
}

impl OpenDocument {
    /// Своё место. `None` — сейчас его не описать: есть неотправленные правки.
    pub fn cursor(&mut self) -> Option<Cursor> {
        let is_aside = match self {
            Self::Writer(own) => own.session.model().open_band().is_some(),
            _ => false,
        };
        each!(self, session => {
            let (base, place) = session.cursor()?;
            let place = if is_aside { None } else { pack(place) };
            Some(Cursor { base, place })
        })
    }

    /// Своё место сообщено другим участникам.
    pub fn tell_place(&mut self) {
        each!(self, session => session.tell_place());
    }

    /// Видят ли другие своё место там, где оно есть.
    pub fn is_place_known(&mut self) -> bool {
        each!(self, session => session.is_place_known())
    }

    /// Показывает место участника. Неразобранное и невозможное место
    /// пропадает с экрана.
    pub fn place_guest(&mut self, guest: Lane, base: u64, place: Option<&[u8]>) {
        match self {
            Self::Writer(own) => {
                let place = read(place, |at: &ro_writer::Selection| {
                    at.anchor.offset < MAX_PLACE && at.head.offset < MAX_PLACE
                });
                put(&mut own.session, guest, base, place);
            }
            Self::Sheets(own) => {
                let place = read(place, |at: &ro_sheets::Selection| {
                    let is_valid =
                        |cell: ro_calc::Cell| cell.row < MAX_ROWS && cell.column < MAX_COLUMNS;
                    is_valid(at.active) && is_valid(at.anchor)
                });
                put(&mut own.session, guest, base, place);
            }
            Self::Slides(own) => {
                let is_valid =
                    |at: ro_slides::Caret| at.paragraph < MAX_PLACE && at.offset < MAX_PLACE;
                let place = read(place, |at: &ro_slides::Selection| {
                    at.text
                        .is_none_or(|text| is_valid(text.anchor) && is_valid(text.head))
                });
                put(&mut own.session, guest, base, place);
            }
            Self::Markdown(own) | Self::Latex(own) => {
                let place = read(place, |at: &ro_source::Selection| {
                    at.anchor < MAX_PLACE && at.head < MAX_PLACE
                });
                put(&mut own.session, guest, base, place);
            }
            Self::Pdf(own) => {
                let place = read(place, |at: &ro_pdf::Selection| {
                    let rect = at.region.unwrap_or_default();
                    let sides = [rect.x, rect.y, rect.width, rect.height];
                    at.page < MAX_PLACE && sides.iter().all(|side| side.is_finite())
                });
                put(&mut own.session, guest, base, place);
            }
        }
    }
}

impl OpenDocument {
    /// Место участника в нынешнем документе, как его поймут остальные.
    pub fn guest_place(&mut self, guest: Lane) -> Option<Vec<u8>> {
        each!(self, session => {
            let mut all = session.guests().iter();
            pack(&all.find(|own| own.0 == guest)?.1)
        })
    }

    /// Переносит своё выделение туда, где работает участник. `false` — его
    /// место неизвестно.
    pub fn visit(&mut self, guest: Lane) -> bool {
        if let Self::Writer(own) = self {
            // Выделение открытого колонтитула относится к его тексту.
            ro_writer::close_band(&mut own.session);
        }
        each!(self, session => {
            let mut all = session.guests().iter();
            let place = all.find(|own| own.0 == guest).map(|own| &own.1);
            let Some(place) = place.cloned() else {
                return false;
            };
            session.select(place);
            true
        })
    }
}
