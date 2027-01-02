//! Адреса и правки каждого редактора.

mod chart_data;
mod comments;
mod conditional;
mod fill;
mod filter;
mod latex;
pub(crate) mod look;
mod pdf;
mod sheet_analysis;
mod sheet_cells;
mod sheet_chart;
mod sheet_comment;
mod sheet_doubts;
mod sheet_figure;
mod sheet_lines;
mod sheet_link;
mod sheet_list;
mod sheet_picture;
mod sheet_pivot;
mod sheet_print;
mod sheet_protection;
mod sheet_slicer;
mod sheet_sources;
mod sheet_table;
mod sheet_what_if;
mod sheets;
mod slides;
mod sort;
mod source;
pub(crate) use source::is_table_edit;
mod structure;
mod validation;
mod writer;
mod writer_band;
mod writer_chart;
mod writer_comment;
mod writer_control;
mod writer_equation;
mod writer_field;
mod writer_layout;
mod writer_list;
mod writer_note;
mod writer_protection;
mod writer_review;
mod writer_section;
mod writer_shape;
mod writer_source;
mod writer_style;
mod writer_table;

pub use pdf::{PdfImage, ocr_doubts, pdf_image};
pub(crate) use pdf::{check_content, duplicate_pages};
pub use sheet_analysis::{QueryInput, page_tables, pdf_tables, select_page};

use std::ops::Range;

use ro_i18n::{Language, Phrase, tr};

use crate::{CommandError, Edit, ErrorCode};

/// Операция есть, но у этого вида документов она не имеет смысла.
fn unsuitable(edit: &Edit, kind: Phrase) -> CommandError {
    let name = edit.name();
    CommandError::with(ErrorCode::Unsupported, |language| {
        let kind = kind.get(language);
        tr!(
            language,
            "операция {name} не применяется к этому виду: {kind}",
            "operation {name} does not apply to this kind: {kind}"
        )
    })
}

/// Выбирает одно вхождение. Несколько совпадений без номера — ошибка: замена
/// всех сразу должна быть осознанной.
fn choose<T: Clone>(
    found: &[T],
    occurrence: Option<usize>,
    address: impl Fn(&T) -> String,
) -> Result<T, CommandError> {
    let count = found.len();
    if count == 0 {
        return Err(CommandError::new(
            ErrorCode::NotFound,
            &Phrase::new("текст не найден", "the text was not found"),
        ));
    }
    match occurrence {
        Some(number) => number
            .checked_sub(1)
            .and_then(|index| found.get(index))
            .cloned()
            .ok_or_else(|| {
                CommandError::with(ErrorCode::NotFound, |language| {
                    tr!(
                        language,
                        "вхождения с номером {number} нет, найдено: {count}",
                        "there is no occurrence {number}, found: {count}"
                    )
                })
            }),
        None if count == 1 => Ok(found[0].clone()),
        None => {
            let places: Vec<String> = found.iter().take(5).map(address).collect();
            let places = places.join(", ");
            Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
                tr!(
                    language,
                    "найдено вхождений: {count} ({places}), уточните at или occurrence",
                    "occurrences found: {count} ({places}), specify at or occurrence"
                )
            }))
        }
    }
}

fn occurrences(text: &str, needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    text.match_indices(needle)
        .map(|(at, found)| at..at + found.len())
        .collect()
}

/// Числа через двоеточие: `3` или `3:7`.
pub(crate) fn parse_span(text: &str) -> Option<(usize, usize)> {
    let (first, last) = text.split_once(':').unwrap_or((text, text));
    let (first, last) = (first.trim().parse().ok()?, last.trim().parse().ok()?);
    (first <= last).then_some((first, last))
}

fn message(error: &impl ro_i18n::Localize) -> CommandError {
    CommandError::invalid(error)
}

/// Значение запроса как текст ячейки документа или слайда.
fn cell_text(value: &serde_json::Value, language: Language) -> String {
    use serde_json::Value;
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(value) => on_off(*value, language),
        Value::Number(number) if language == Language::Russian => {
            number.to_string().replace('.', ",")
        }
        other => other.to_string(),
    }
}

/// Короткая запись логического состояния для перечня изменений.
fn on_off(value: bool, language: Language) -> String {
    language.pick(["нет", "да"], ["no", "yes"])[usize::from(value)].to_owned()
}

/// В DOCX и PPTX объединение собирает текст всех ячеек, удалять нечего.
fn no_discard() -> CommandError {
    CommandError::new(
        crate::ErrorCode::Unsupported,
        &ro_i18n::Phrase::new(
            "discard относится только к XLSX: здесь текст ячеек собирается в первой",
            "discard applies to XLSX only: here the text of the cells is gathered in the first one",
        ),
    )
}
