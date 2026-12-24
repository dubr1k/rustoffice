//! Документ любого из редакторов вместе с исходным файлом.
//!
//! Окно, CLI и MCP открывают файлы здесь, поэтому вид документа, ограничения
//! и предупреждения у них одинаковы. Доступа к диску этот пакет не имеет.

mod binary;
mod clock;
mod comparison;
mod document;
mod error;
mod flavor;
mod foreign;
mod iwork;
mod joint;
mod kind;
mod locked;
mod pages;
mod parts;
mod picture;
mod recording;
mod returning;
mod salt;
mod words;

pub use clock::{
    local_seconds, local_time, now, spreadsheet_now, utc_stamp, zoned_stamp, zoned_time,
};
pub use comparison::Joining;
pub use document::{OpenDocument, OpenOptions, Opened, Traits};
pub use error::DocumentError;
pub use foreign::{Foreign, Origin, delimiter_name};
pub use joint::{Arrival, BatchParcel, Cursor, RecordParcel};
pub use kind::DocumentKind;
pub use pages::read_pages;
pub use parts::{PartChanges, part_changes};
pub use picture::{read_picture, stored_pixels};
pub use recording::read_recording;
pub use ro_codecs::charset::Charset;
pub use ro_delimited::{DELIMITERS, Options as TableOptions};
pub use ro_encryption::Password;
pub use ro_vba::unwritable as unwritable_code;
pub use salt::lock;
pub use words::{is_split, prose};
