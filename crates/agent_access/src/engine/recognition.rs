//! Распознавание сканов для операции `recognize`.

use std::sync::Arc;

use ro_commands::{Edit, plan};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Phrase};
use ro_ocr::{DEFAULT_LANGUAGES, Reader};
use ro_pdf::OcrLayer;

use super::Call;
use crate::Failure;

const LABEL: Phrase = Phrase::new("Проверка области", "Area check");

/// Распознаёт области до подготовки плана. Остальные операции не меняются.
///
/// Сначала каждая операция получает области без слов, и весь запрос
/// проверяется с ними. Заведомо неверный запрос не ждёт распознавания, а ответ
/// на него не зависит от установленных языков. Окончательно правки проверяет
/// общий план.
pub(super) fn recognize(
    document: &OpenDocument,
    bytes: &Arc<[u8]>,
    edits: &mut [Edit],
    call: &Call<'_>,
    language: Language,
) -> Result<(), Failure> {
    let is_scan = |edit: &Edit| matches!(edit, Edit::Recognize { .. });
    if document.kind() != DocumentKind::Pdf || !edits.iter().any(is_scan) {
        return Ok(());
    }
    let mut places = Vec::new();
    for index in 0..edits.len() {
        let (before, rest) = edits.split_at_mut(index);
        let Some(Edit::Recognize { .. }) = rest.first() else {
            continue;
        };
        // Страницы и свободные сканы считаются после предыдущих правок.
        let mut state = document.clone();
        if !before.is_empty() {
            plan(&state, before, LABEL, language)?.apply(&mut state)?;
        }
        let OpenDocument::Pdf(opened) = &state else {
            continue;
        };
        let model = opened.session.model();
        let layers = rest[0].scan_areas(model);
        let layers = layers.map_err(|error| Failure::from(error).in_edit(index))?;
        let own: Vec<_> = layers
            .iter()
            .map(|(page, _)| model.pages[*page].place())
            .collect();
        places.push((index, own));
        if let Edit::Recognize { layers: known, .. } = &mut rest[0] {
            *known = layers;
        }
    }
    plan(document, edits, LABEL, language)?;

    let mut reader = Reader::open(Arc::clone(bytes))?;
    for (index, places) in places {
        let Edit::Recognize {
            languages, layers, ..
        } = &mut edits[index]
        else {
            continue;
        };
        let languages = languages.as_deref().unwrap_or(DEFAULT_LANGUAGES);
        let mut read = |place, layer: &OcrLayer| {
            let read = reader.read(place, layer.region, languages, call.cancel);
            read.map_err(|error| Failure::from(error).in_edit(index))
        };
        for (place, (_, layer)) in places.iter().zip(layers) {
            *layer = read(place, layer)?;
        }
    }
    Ok(())
}
