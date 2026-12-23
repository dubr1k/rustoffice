//! Предупреждения о состоянии документа.

use ro_calc::{CalculationState, CellKey};
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_sheets::Workbook;

/// Больше неподходящих значений листа не считаем.
const MAX_INVALID: usize = 1000;

/// Что пользователю стоит знать до того, как он доверится результату.
pub fn warnings(document: &OpenDocument, language: Language) -> Vec<String> {
    let origin = document.origin().map(|origin| origin.describe(language));
    let notices = document.notices().into_iter();
    let mut output: Vec<String> = origin
        .into_iter()
        .chain(notices.map(|notice| notice.get(language).to_owned()))
        .collect();
    if document.password().is_some() && document.can_lock() {
        let text = language.pick(
            "Документ зашифрован паролем. Копию в этом же формате откроет тот же пароль, у экспорта пароля нет",
            "The document is encrypted. A copy in the same format opens with the same password, exports have no password",
        );
        output.push(text.to_owned());
    }
    match document {
        OpenDocument::Sheets(opened) => output.extend(cells(opened.session.model(), language)),
        OpenDocument::Pdf(opened) => {
            let model = opened.session.model();
            output.extend(words(model, language));
            output.extend(marked(model, language));
        }
        _ => {}
    }
    output
}

/// Распознанные слова, в которых служба OCR не уверена.
fn words(document: &ro_pdf::Document, language: Language) -> Option<String> {
    let pages = document.pages.iter().enumerate();
    let doubtful: Vec<String> = pages
        .flat_map(|(page, content)| {
            let words = content
                .ocr
                .iter()
                .flat_map(|layer| &layer.words)
                .enumerate();
            words
                .filter(|(_, word)| word.is_doubtful())
                .map(move |(index, word)| format!("{}/w{} {}", page + 1, index + 1, word.text))
        })
        .collect();
    let what = language.pick(
        "сверьте со сканом распознанные слова",
        "check these recognized words against the scan",
    );
    (!doubtful.is_empty()).then(|| list(what, &doubtful, language))
}

/// Отметка сама ничего не удаляет, а выглядит так, будто удаляет.
fn marked(document: &ro_pdf::Document, language: Language) -> Option<String> {
    let count = document.count_marks();
    (count > 0 && !document.redacts).then(|| {
        tr!(
            language,
            "отмечено к удалению, но ещё не удалено: {count}",
            "marked for redaction but not removed yet: {count}"
        )
    })
}

/// Число находок и первые пять из них.
fn list(what: &str, places: &[String], language: Language) -> String {
    let count = places.len();
    let more = if count > 5 { ", …" } else { "" };
    let places = places[..count.min(5)].join(", ");
    tr!(
        language,
        "{what}: {count} ({places}{more})",
        "{what}: {count} ({places}{more})"
    )
}

fn cells(book: &Workbook, language: Language) -> Vec<String> {
    let mut output = Vec::new();
    let (mut stale, mut circular, mut unsupported, mut errors) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for sheet in book.book.sheets() {
        for (cell, _) in sheet.formulas() {
            let key = CellKey::new(sheet.id, cell);
            let view = book.book.view(key);
            match view.state {
                CalculationState::Stale => stale.push(key),
                CalculationState::Circular => circular.push(key),
                CalculationState::Unsupported(_) => unsupported.push(key),
                CalculationState::Current if view.value.is_error() => errors.push(key),
                CalculationState::Current => {}
            }
        }
    }
    let mut report = |cells: Vec<CellKey>, russian: &str, english: &str| {
        if cells.is_empty() {
            return;
        }
        let places: Vec<String> = cells.iter().map(|key| book.address(*key)).collect();
        output.push(list(language.pick(russian, english), &places, language));
    };
    report(
        stale,
        "ячейки ждут пересчёта",
        "cells waiting for recalculation",
    );
    report(circular, "циклические ссылки", "circular references");
    report(
        unsupported,
        "показаны сохранённые значения, функция не вычисляется",
        "saved values are shown, the function is not evaluated",
    );
    report(errors, "формулы с ошибкой", "formulas with an error");
    let sheets = book.book.sheets().iter();
    let invalid = sheets.flat_map(|sheet| {
        let cells = book.invalid_cells(sheet.id, None, MAX_INVALID, language);
        cells
            .into_iter()
            .map(move |cell| CellKey::new(sheet.id, cell))
    });
    report(
        invalid.collect(),
        "значения не подходят проверке данных",
        "values do not match the data validation",
    );
    output
}
