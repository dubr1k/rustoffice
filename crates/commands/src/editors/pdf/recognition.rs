//! Распознанный текст: области для службы OCR и готовые слои.

use ro_i18n::Phrase;
use ro_pdf::{Document, OcrLayer, Rect};

use super::{lines, message, page_index, rect};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, ErrorCode};

impl Edit {
    /// Области операции `recognize` ещё без слов: названная, все сканы страницы
    /// или все сканы документа. Номер страницы — с нуля.
    pub fn scan_areas(&self, document: &Document) -> Result<Vec<(usize, OcrLayer)>, CommandError> {
        let Self::Recognize {
            page, rect: area, ..
        } = self
        else {
            return Ok(Vec::new());
        };
        let areas: Vec<(usize, Rect)> = match (page, area) {
            (Some(page), Some(area)) => vec![(page_index(document, *page)?, rect(*area))],
            (Some(page), None) => {
                let index = page_index(document, *page)?;
                let scans = document.pages[index].scans().into_iter();
                scans.map(|area| (index, area)).collect()
            }
            (None, None) => document.scans(),
            (None, Some(_)) => {
                return Err(CommandError::invalid(&Phrase::new(
                    "для rect нужен номер страницы page",
                    "rect needs a page number in page",
                )));
            }
        };
        if areas.is_empty() {
            return Err(message(&ro_pdf::EditError::NoScans));
        }
        let mut output = Vec::with_capacity(areas.len());
        for (page, area) in areas {
            let region = document.ocr_region(page, area);
            let layer = OcrLayer {
                region: region.map_err(|error| message(&error))?,
                turns: document.pages[page].turns,
                ..OcrLayer::default()
            };
            output.push((page, layer));
        }
        Ok(output)
    }
}

/// Добавляет слои, которые прочитала служба OCR.
pub(super) fn accept(
    scratch: &mut Scratch<Document>,
    layers: &[(usize, OcrLayer)],
) -> Result<Vec<Change>, CommandError> {
    if layers.is_empty() {
        return Err(CommandError::new(
            ErrorCode::Unsupported,
            &Phrase::new(
                "распознавание здесь недоступно: служба OCR не подключена",
                "recognition is not available here: the OCR service is not connected",
            ),
        ));
    }
    let mut output = Vec::new();
    for (page, layer) in layers {
        let model = scratch.model();
        let edit = model.accept_scans(vec![(*page, layer.clone())]);
        let edit = edit.map_err(|error| message(&error))?;
        let known = model.pages[*page].ocr.iter();
        let known = known.map(|layer| layer.words.len()).sum();
        output.extend(lines(page + 1, layer, known));
        scratch.commit(edit)?;
    }
    Ok(output)
}
