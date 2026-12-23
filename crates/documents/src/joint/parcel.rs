//! Правки и записи общего порядка в пути между участниками.

use rmp_serde::config::BytesMode;
use ro_session::{Batch, Record};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::DocumentKind;

/// Вложенность правки: таблица в ячейке таблицы внутри группы фигур и
/// подобное. Более глубокая запись переполнила бы стек.
const MAX_DEPTH: usize = 512;

macro_rules! parcels {
    ($(#[$note:meta])* $name:ident, $inner:ident, $item:ident) => {
        $(#[$note])*
        pub struct $name(pub(super) $inner);

        pub(super) enum $inner {
            Writer($item<ro_writer::Operation>),
            Sheets($item<ro_sheets::Operation>),
            Slides($item<ro_slides::Operation>),
            Source($item<ro_source::Operation>),
            Pdf($item<ro_pdf::Operation>),
        }

        impl $name {
            /// Разбирает посылку для документа этого вида. Чужая запись
            /// может быть любой, поэтому размер и вложенность ограничены.
            pub fn read(kind: DocumentKind, bytes: &[u8]) -> Option<Self> {
                Some(Self(match kind {
                    DocumentKind::Writer => $inner::Writer(unpack(bytes)?),
                    DocumentKind::Sheets => $inner::Sheets(unpack(bytes)?),
                    DocumentKind::Slides => $inner::Slides(unpack(bytes)?),
                    DocumentKind::Markdown | DocumentKind::Latex => {
                        $inner::Source(unpack(bytes)?)
                    }
                    DocumentKind::Pdf => $inner::Pdf(unpack(bytes)?),
                }))
            }
        }
    };
}

parcels! {
    /// Правка участника для ведущего.
    BatchParcel, AnyBatch, Batch
}

parcels! {
    /// Запись общего порядка для участника.
    RecordParcel, AnyRecord, Record
}

pub(super) fn pack(value: &impl Serialize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let output = rmp_serde::Serializer::new(&mut bytes);
    let mut output = output.with_bytes(BytesMode::ForceIterables);
    value.serialize(&mut output).ok()?;
    Some(bytes)
}

pub(super) fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let mut input = rmp_serde::Deserializer::from_read_ref(bytes);
    input.set_max_depth(MAX_DEPTH);
    T::deserialize(&mut input).ok()
}
