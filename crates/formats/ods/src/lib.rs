//! Таблицы OpenDocument в общую книгу и обратно.
//!
//! Файл чужой: сценарии не выполняются, ссылки наружу не открываются. Формулы
//! переводятся между OpenFormula и записью Excel.

mod condition;
mod formula;
mod number;
mod protection;
mod read;
mod write;

use ro_sheets::Period;

pub use read::read;
pub use write::write;

/// Один шаг отступа Excel в пунктах.
const INDENT: f64 = 9.0;

/// Периоды условного форматирования в записи LibreOffice.
const PERIODS: [(&str, Period); 10] = [
    ("yesterday", Period::Yesterday),
    ("today", Period::Today),
    ("tomorrow", Period::Tomorrow),
    ("last-7-days", Period::LastSevenDays),
    ("last-week", Period::LastWeek),
    ("this-week", Period::ThisWeek),
    ("next-week", Period::NextWeek),
    ("last-month", Period::LastMonth),
    ("this-month", Period::ThisMonth),
    ("next-month", Period::NextMonth),
];

/// Служебные поля колонтитула: код Excel и элемент OpenDocument.
const FIELDS: [(char, &str); 7] = [
    ('P', "page-number"),
    ('N', "page-count"),
    ('D', "date"),
    ('T', "time"),
    ('A', "sheet-name"),
    ('F', "file-name"),
    ('Z', "file-name"),
];
