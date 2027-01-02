//! Свойства документа в составном файле: наборы свойств OLE (MS-OLEPS).

mod read;
mod write;

use ro_properties::Property;

pub use read::{program, properties};
pub use write::set_properties;

const SUMMARY: &str = "\u{5}SummaryInformation";
const DOCUMENT: &str = "\u{5}DocumentSummaryInformation";

/// Номера свойств в основном наборе.
const IN_SUMMARY: [(u32, Property); 6] = [
    (2, Property::Title),
    (3, Property::Subject),
    (4, Property::Author),
    (5, Property::Keywords),
    (6, Property::Description),
    (8, Property::LastAuthor),
];
/// И в дополнительном.
const IN_DOCUMENT: [(u32, Property); 3] = [
    (2, Property::Category),
    (14, Property::Manager),
    (15, Property::Company),
];
const CREATED: u32 = 12;
const MODIFIED: u32 = 13;
const PROGRAM: u32 = 18;
/// Имена свойств, добавленных пользователем.
const NAMES: u32 = 0;
const CODE_PAGE: u32 = 1;

/// Секунд между началом 1601 и 1970 годов.
const EPOCH: i64 = 11_644_473_600;
