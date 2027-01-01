mod bookmarks;
mod content;
mod dimension;
mod fields;
mod labels;
mod links;
mod marks;
mod matches;
mod pages;
mod placing;
mod redaction;
mod scans;

pub use content::LineChange;
pub use dimension::Dimension;
pub use labels::{Numbering, PageLabel};
pub use links::{LinkAddress, LinkEdit};
pub use marks::{Caption, MarkStyle};
pub use placing::Reach;
pub use redaction::Echo;

use crate::{
    AnnotationId, Document, EditError, OcrLayer, Operation, PageSource, PdfTransaction, Rect,
};
use ro_i18n::Phrase;

/// Наименьшая сторона области в пунктах.
const MIN_SIDE: f32 = 2.0;

impl Document {
    pub(super) fn next_annotation(&self) -> AnnotationId {
        let pages = self.pages.iter();
        let known = pages.flat_map(|page| &page.annotations).map(|own| own.id.0);
        AnnotationId(self.lane.next(known.chain([0])))
    }

    /// Обрезает область по странице и проверяет, что от неё что-то осталось.
    pub fn region(&self, page: usize, region: Rect) -> Result<Rect, EditError> {
        self.page(page)?
            .bounds()
            .intersection(&region)
            .filter(|rect| rect.width >= MIN_SIDE && rect.height >= MIN_SIDE)
            .ok_or(EditError::InvalidRegion)
    }

    /// Проверяет, что область можно распознавать без дублирования текста.
    pub fn ocr_region(&self, page: usize, region: Rect) -> Result<Rect, EditError> {
        if self.page(page)?.source == PageSource::Blank {
            return Err(EditError::BlankPage);
        }
        let region = self.region(page, region)?;
        if self.page(page)?.has_text_in(&region) {
            return Err(EditError::AlreadyHasText);
        }
        Ok(region)
    }

    /// Принимает просмотренный результат распознавания.
    pub fn accept_ocr(&self, page: usize, layer: OcrLayer) -> Result<PdfTransaction, EditError> {
        let index = self.page(page)?.ocr.len();
        Ok(PdfTransaction::single(
            Phrase::new("Распознанный текст", "Recognized text"),
            Operation::AddOcr { page, index, layer },
        ))
    }

    pub fn correct_word(
        &self,
        page: usize,
        layer: usize,
        word: usize,
        text: &str,
    ) -> Result<PdfTransaction, EditError> {
        self.page(page)?
            .ocr
            .get(layer)
            .and_then(|layer| layer.words.get(word))
            .ok_or(EditError::UnknownWord)?;
        crate::operation::check_ocr_text(text)?;
        Ok(PdfTransaction::single(
            Phrase::new("Исправление слова", "Correct word"),
            Operation::SetOcrWord {
                page,
                layer,
                word,
                text: text.into(),
                corrected: true,
            },
        ))
    }
}
