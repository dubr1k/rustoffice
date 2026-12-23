//! Запись объектов PDF на уровне байтов. Значения копируются из исходника
//! без разбора, поэтому незнакомые ключи сохраняются.

mod lexer;
mod relink;
mod stream;
mod trailer;
mod update;

pub(crate) use lexer::{Entries, elements};
pub(crate) use relink::{ObjectId, reference, relink};
pub(crate) use stream::{Operator, number, operators, plain_name, string_bytes};
pub(crate) use trailer::{Trailer, TrailerKind};
pub(crate) use update::{Update, name, text_string};
