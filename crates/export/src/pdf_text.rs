//! Текстовый слой выбранных страниц PDF в одном файле UTF-8.

mod flow;

pub(super) use flow::reading_order;

use ro_i18n::Phrase;
use ro_pdf::Document;
use ro_tasks::Cancel;

use crate::{ExportError, Exported, Order, Outcome, Progress, booklet};

pub(super) fn extract(
    document: &Document,
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Outcome, ExportError> {
    cancel.check()?;
    let pages = booklet::chosen(order.pages.as_ref(), document.pages.len())?;
    if pages.is_empty() {
        return Err(ExportError::Empty);
    }
    let mut text = String::new();
    let mut missing = false;
    for (index, &number) in pages.iter().enumerate() {
        cancel.check()?;
        progress(index, pages.len());
        let page = &document.pages[number];
        // До записи очищенной копии под отметками ещё есть исходный текст.
        if page.may_hide_data(&page.bounds()) {
            return Err(ExportError::PdfText(Phrase::new(
                "На выбранных страницах есть отметки удаления или неизвестные пометки. Проверьте их и экспортируйте текст из очищенной копии",
                "The selected pages contain pending redactions or unknown annotations. Check them and export text from the redacted copy",
            )));
        }
        let content = reading_order(page);
        missing |= content.trim().is_empty();
        if index != 0 {
            text.push_str("\n\n");
        }
        text.push_str(&content);
    }
    cancel.check()?;
    if text.trim().is_empty() {
        return Err(ExportError::PdfText(Phrase::new(
            "На выбранных страницах нет текста. Для сканов сначала запустите распознавание и подтвердите результат",
            "The selected pages have no text. For scans, run OCR and confirm the result first",
        )));
    }
    let mut outcome = Outcome::default();
    outcome.files.push(Exported {
        page: None,
        bytes: text.into_bytes(),
    });
    if missing {
        outcome.notes.push(Phrase::new(
            "На части страниц нет текста. Чтобы включить текст со сканов, распознайте его и подтвердите результат",
            "Some pages have no text. To include text from scans, run OCR and confirm the result",
        ));
    }
    Ok(outcome)
}
