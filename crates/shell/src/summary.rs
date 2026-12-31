//! Краткие сведения о выделении для строки состояния.

use ro_calc::{Value, coerce, numeric};
use ro_documents::OpenDocument;
use ro_i18n::{Language, plural, tr};
use ro_slides::PageKind;

/// Ячеек больше этого строка состояния не суммирует: ввод важнее.
const MAX_CELLS: usize = 200_000;

pub fn summary(document: &OpenDocument, language: Language) -> String {
    match document {
        OpenDocument::Writer(opened) => {
            let document = opened.session.model();
            let selected = *opened.session.selection();
            if !selected.is_caret() {
                let stats = document.text_statistics(Some(selected), true);
                let count = stats.words;
                let size = if count == 0 {
                    let n = stats.characters;
                    let unit = plural(
                        language,
                        n as u64,
                        ["символ", "символа", "символов"],
                        ["character", "characters"],
                    );
                    format!("{n} {unit}")
                } else {
                    word_count(count, language)
                };
                return tr!(language, "Выделено: {size}", "Selected: {size}");
            }
            let count = document.whole().text_statistics(None, true).words;
            word_count(count, language)
        }
        OpenDocument::Sheets(opened) => sheet_summary(&opened.session, &[], language),
        OpenDocument::Slides(opened) => {
            let show = opened.session.model();
            let slide = opened.session.selection().slide;
            if let PageKind::Layout(layout) = slide.kind() {
                let layout = show.layouts.get(layout.0 as usize);
                let name = layout.map_or("", |layout| layout.name.as_str());
                return tr!(language, "Макет «{name}»", "Layout \"{name}\"");
            }
            if let PageKind::Master(at) = slide.kind() {
                let number = at + 1;
                return tr!(language, "Образец {number}", "Master {number}");
            }
            let index = show.index_of(opened.session.selection().slide).unwrap_or(0) + 1;
            let count = show.slides.len();
            tr!(
                language,
                "Слайд {index} из {count}",
                "Slide {index} of {count}"
            )
        }
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let source = opened.session.model();
            let head = ro_text::floor(source.text(), opened.session.selection().head);
            let line = source.line_of(head);
            let start = source.text()[..head].rfind('\n').map_or(0, |at| at + 1);
            let column = source.text()[start..head].chars().count() + 1;
            let (_, count, _) = source.text_counts();
            let words = word_count(count, language);
            tr!(
                language,
                "Строка {line}, символ {column} · {words}",
                "Line {line}, column {column} · {words}"
            )
        }
        OpenDocument::Pdf(opened) => {
            let page = opened.session.selection().page + 1;
            let count = opened.session.model().pages.len();
            tr!(
                language,
                "Страница {page} из {count}",
                "Page {page} of {count}"
            )
        }
    }
}

/// Число слов с единицей измерения на языке интерфейса.
pub fn word_count(count: usize, language: Language) -> String {
    let name = plural(
        language,
        count as u64,
        ["слово", "слова", "слов"],
        ["word", "words"],
    );
    format!("{count} {name}")
}

/// Сумма, среднее и количество для выделенных чисел, как в Excel.
pub fn sheet_summary(
    session: &ro_sheets::SheetsSession,
    extra: &[ro_calc::Range],
    language: Language,
) -> String {
    let (book, selection) = (session.model(), session.selection());
    let range = selection.range();
    if range.is_single() && extra.is_empty() {
        return book.address(selection.key());
    }
    let inside = book
        .selected_values(selection, extra)
        .filter(|(_, value)| !value.is_blank());
    let mut output = if extra.is_empty() {
        format!("{}×{}", range.rows(), range.columns())
    } else {
        let count = extra.len() + 1;
        let unit = plural(
            language,
            count as u64,
            ["диапазон", "диапазона", "диапазонов"],
            ["range", "ranges"],
        );
        format!("{count} {unit}")
    };
    let (mut sum, mut numbers, mut filled) = (0.0, 0_u32, 0_usize);
    for (_, value) in inside.take(MAX_CELLS + 1) {
        if filled == MAX_CELLS {
            return output;
        }
        filled += 1;
        if let Value::Number(number) = value {
            sum += number;
            numbers += 1;
        }
    }
    let show = |number: f64| {
        let value = Value::Number(numeric::round15(number));
        coerce::to_text(&value, language)
            .unwrap_or_default()
            .to_string()
    };
    if numbers > 0 {
        let (total, average) = (show(sum), show(sum / f64::from(numbers)));
        output += &tr!(
            language,
            " · Сумма: {total} · Среднее: {average}",
            " · Sum: {total} · Average: {average}"
        );
    }
    if filled > 0 {
        output += &tr!(language, " · Заполнено: {filled}", " · Count: {filled}");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_calc::{Cell, CellKey, Range};
    use ro_sheets::{Selection, SheetsSession, Workbook};

    #[test]
    fn overlapping_ranges_count_each_value_once() {
        let book = Workbook::with_sheet("Data").unwrap();
        let sheet = book.first_sheet().unwrap();
        let mut session = SheetsSession::new(book);
        for (row, value) in [10., 20., 30., 99.].into_iter().enumerate() {
            let key = CellKey::new(sheet, Cell::new(row as u32, 0));
            session
                .commit(session.model().set_value(key, Value::Number(value)))
                .unwrap();
        }
        session.select(Selection {
            sheet,
            active: Cell::new(1, 0),
            anchor: Cell::new(2, 0),
        });
        let extra = [Range::new(Cell::new(0, 0), Cell::new(1, 0))];
        assert_eq!(
            sheet_summary(&session, &extra, Language::English),
            "2 ranges · Sum: 60 · Average: 20 · Count: 3"
        );
        assert_eq!(
            sheet_summary(&session, &extra, Language::Russian),
            "2 диапазона · Сумма: 60 · Среднее: 20 · Заполнено: 3"
        );
    }
}
