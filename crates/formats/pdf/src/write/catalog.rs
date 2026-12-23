//! Каталог файла. Его меняют подписи страниц и закладки, а новая редакция
//! объекта должна быть одна.

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::Dict;

use super::STRUCTURE;
use crate::PdfError;
use crate::syntax::{Entries, Update};

pub(super) struct Catalog<'a> {
    pub root: Dict<'a>,
    id: (u32, u16),
    entries: Entries,
    is_changed: bool,
}

impl<'a> Catalog<'a> {
    pub fn open(pdf: &'a Pdf) -> Result<Self, PdfError> {
        let unsupported = || PdfError::Unsupported(STRUCTURE);
        let id = pdf.xref().root_id();
        let root = pdf.xref().get::<Dict<'a>>(id).ok_or_else(unsupported)?;
        let generation = u16::try_from(id.gen_number).map_err(|_| unsupported())?;
        Ok(Self {
            entries: Entries::parse(root.data()).ok_or_else(unsupported)?,
            id: (id.obj_number, generation),
            root,
            is_changed: false,
        })
    }

    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.entries.get(key)
    }

    pub fn set(&mut self, key: &str, value: impl Into<Vec<u8>>) {
        self.entries.set(key, value);
        self.is_changed = true;
    }

    pub fn remove(&mut self, key: &str) {
        self.entries.remove(key);
        self.is_changed = true;
    }

    pub fn write(self, update: &mut Update) {
        if self.is_changed {
            update.replace(self.id, self.entries.to_bytes());
        }
    }
}
