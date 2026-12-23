//! Что удаление областей PDF оставляет в файле.

use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_pdf::{Document, Echo};

/// Больше мест человек не проверит.
const MAX_PLACES: usize = 20;
/// Длина текста вокруг находки.
const EXCERPT: usize = 60;

fn describe(echo: &Echo, language: Language) -> String {
    let short = |text: &str| -> String {
        let text = text.trim().replace('\n', " ");
        match text.chars().count() > EXCERPT {
            true => text.chars().take(EXCERPT).chain(['…']).collect(),
            false => text,
        }
    };
    match echo {
        Echo::Page(page, text) => {
            let (page, text) = (page + 1, short(text));
            tr!(
                language,
                "страница {page}: «{text}»",
                "page {page}: “{text}”"
            )
        }
        Echo::Annotation(page, text) => {
            let (page, text) = (page + 1, short(text));
            tr!(
                language,
                "пометка на странице {page}: «{text}»",
                "annotation on page {page}: “{text}”"
            )
        }
        Echo::Bookmark(text) => {
            let text = short(text);
            tr!(language, "закладка «{text}»", "bookmark “{text}”")
        }
        Echo::Property(text) => {
            let text = short(text);
            tr!(
                language,
                "сведения о файле: «{text}»",
                "file properties: “{text}”"
            )
        }
        Echo::Field(name) => tr!(language, "поле формы «{name}»", "form field “{name}”"),
    }
}

/// Места, где отмеченный текст встречается ещё раз.
pub fn echoes(document: &Document, language: Language) -> Vec<String> {
    let found = document.echoes();
    let more = found.len().saturating_sub(MAX_PLACES);
    let places = found.iter().take(MAX_PLACES);
    let mut output: Vec<String> = places.map(|echo| describe(echo, language)).collect();
    if more > 0 {
        output.push(tr!(language, "и ещё {more}", "and {more} more"));
    }
    output
}

/// Предупреждения о документе, области которого удаляются при записи.
pub fn leftovers(document: &OpenDocument, language: Language) -> Vec<String> {
    let OpenDocument::Pdf(opened) = document else {
        return Vec::new();
    };
    let model = opened.session.model();
    if !model.redacts {
        return Vec::new();
    }
    let mut output = vec![
        language
            .pick(
                "Из копии удалена разметка для программ чтения с экрана: она повторяет текст страниц",
                "The markup for screen readers is removed from the copy: it repeats the text of the pages",
            )
            .to_owned(),
    ];
    let places = echoes(model, language);
    if !places.is_empty() {
        let places = places.join("; ");
        output.push(tr!(
            language,
            "Удалённый текст остался в других местах: {places}",
            "The removed text remains in other places: {places}"
        ));
    }
    output
}
