//! Связь абзацев на страницах с местами в исходнике.

use ro_writer::{Document, ParagraphId};

/// Место в файле проекта, из которого взят абзац.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagePlace {
    /// Номер файла в списке сборки.
    pub file: usize,
    /// Байт от начала файла.
    pub at: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageMap {
    /// Абзацы по порядку документа.
    pub places: Vec<(ParagraphId, PagePlace)>,
    /// Номер открытого файла в списке сборки, если он туда попал.
    pub own: Option<usize>,
}

impl PageMap {
    /// Абзац, в который попала каретка исходника.
    pub(crate) fn paragraph(&self, caret: usize) -> Option<ParagraphId> {
        // Макросы кладут абзацы вразнобой, поэтому ищется ближайшее место.
        let own = self
            .places
            .iter()
            .filter(|(_, place)| Some(place.file) == self.own && place.at <= caret);
        own.max_by_key(|(_, place)| place.at).map(|(id, _)| *id)
    }

    /// Откуда взят абзац. У сносок и списков места может не быть, тогда
    /// подходит абзац перед ними.
    pub(crate) fn place(&self, document: &Document, id: ParagraphId) -> Option<PagePlace> {
        let index = document.index_of(id).ok()?;
        let mut before = self.places.iter().rev();
        let found = before.find(|(id, _)| document.index_of(*id).is_ok_and(|own| own <= index));
        found.map(|(_, place)| *place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_finds_the_nearest_paragraph_of_its_file() {
        let place = |id, file, at| (ParagraphId(id), PagePlace { file, at });
        let map = PageMap {
            places: vec![place(0, 0, 10), place(1, 1, 30), place(2, 0, 50)],
            own: Some(0),
        };
        assert_eq!(map.paragraph(5), None);
        assert_eq!(map.paragraph(40), Some(ParagraphId(0)));
        assert_eq!(map.paragraph(50), Some(ParagraphId(2)));
    }
}
