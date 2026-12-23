//! Распознавание всех сканов документа.

use ro_i18n::Phrase;

use crate::{Document, EditError, OcrLayer, Operation, Page, PageSource, PdfTransaction, Rect};

/// Меньшие изображения — значки и логотипы, а не сканы.
const MIN_SIDE: f32 = 36.0;
const MIN_SHARE: f32 = 0.04;

impl Page {
    /// Области с изображениями, под которыми ещё нет текста. Скан из полос
    /// распознаётся целиком: строка могла попасть на стык.
    pub fn scans(&self) -> Vec<Rect> {
        if self.source == PageSource::Blank {
            return Vec::new();
        }
        let sheet = self.width * self.height;
        let inside = self.shown_images();
        let inside = inside.filter_map(|(_, rect)| rect.intersection(&self.bounds()));
        let images: Vec<Rect> = inside.collect();
        let Some(whole) = images.iter().copied().reduce(|all, rect| all.union(&rect)) else {
            return Vec::new();
        };
        let is_large = |rect: &Rect| {
            let share = rect.width * rect.height / sheet.max(1.0);
            rect.width >= MIN_SIDE && rect.height >= MIN_SIDE && share >= MIN_SHARE
        };
        if is_large(&whole) && !self.has_text_in(&whole) {
            return vec![whole];
        }
        let mut output: Vec<Rect> = Vec::new();
        for rect in images.into_iter().filter(is_large) {
            // Одно изображение поверх другого дало бы текст дважды.
            let is_free = output.iter().all(|known| !known.intersects(&rect));
            if is_free && !self.has_text_in(&rect) {
                output.push(rect);
            }
        }
        output
    }
}

impl Document {
    /// Все нераспознанные сканы: страница и область.
    pub fn scans(&self) -> Vec<(usize, Rect)> {
        let pages = self.pages.iter().enumerate();
        let scans = pages.flat_map(|(index, page)| {
            let scans = page.scans().into_iter();
            scans.map(move |rect| (index, rect))
        });
        scans.collect()
    }

    /// Добавляет распознанные слои одним шагом отмены.
    pub fn accept_scans(
        &self,
        layers: Vec<(usize, OcrLayer)>,
    ) -> Result<PdfTransaction, EditError> {
        let mut operations = Vec::new();
        for (page, layer) in layers {
            self.ocr_region(page, layer.region)?;
            let taken = operations.iter().filter(
                |known| matches!(known, Operation::AddOcr { page: other, .. } if *other == page),
            );
            let index = self.page(page)?.ocr.len() + taken.count();
            operations.push(Operation::AddOcr { page, index, layer });
        }
        if operations.is_empty() {
            return Err(EditError::NoScans);
        }
        let label = Phrase::new("Распознанный документ", "Recognized document");
        Ok(PdfTransaction::new(label, operations))
    }

    /// Следующая после `page` страница, где есть сомнительные слова. После
    /// последней поиск начинается сначала.
    pub fn next_doubt(&self, page: usize) -> Option<usize> {
        let count = self.pages.len();
        let mut others = (1..=count).map(|step| (page + step) % count);
        others.find(|index| {
            let mut words = self.pages[*index].ocr.iter().flat_map(|layer| &layer.words);
            words.any(crate::OcrWord::is_doubtful)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextFragment;

    #[test]
    fn scans_are_found_without_known_text() {
        let mut page = Page::blank(600.0, 800.0);
        page.source = PageSource::File(0);
        let strips = [
            Rect::new(0.0, 0.0, 600.0, 400.0),
            Rect::new(0.0, 400.0, 600.0, 400.0),
        ];
        page.images = strips.into();
        assert_eq!(page.scans(), [Rect::new(0.0, 0.0, 600.0, 800.0)]);
        page.text.push(TextFragment {
            text: "Header".to_owned(),
            rect: Rect::new(20.0, 20.0, 80.0, 12.0),
        });
        assert_eq!(page.scans(), [strips[1]]);
        page.images = vec![Rect::new(10.0, 700.0, 30.0, 30.0)];
        assert!(page.scans().is_empty());
    }
}
