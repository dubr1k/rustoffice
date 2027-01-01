//! Что в новой формуле стоит проверить глазами. Формула уже посчитана на
//! копии книги, поэтому видны её итог и ячейки, которые она читает.

use ro_calc::syntax::{PrintStyle, RefStyle, print};
use ro_calc::{Area, CalculationState, Cell, CellKey};
use ro_i18n::{Language, tr};
use ro_sheets::Workbook;

use super::sheets::occupied;

/// Больше пустых областей в одном замечании никто не прочитает.
const MAX_BLANKS: usize = 3;

/// Замечания к ячейке, которую правка заполнила.
pub(super) fn find(
    book: &Workbook,
    before: &Workbook,
    key: CellKey,
    language: Language,
) -> Vec<String> {
    let view = book.book.view(key);
    let mut output = Vec::new();
    let mut add = |russian: &str, english: &str| {
        output.push(language.pick(russian, english).to_owned());
    };
    if view.formula.is_none() {
        if before.book.view(key).formula.is_some() && !view.value.is_blank() {
            add(
                "формула заменена готовым значением",
                "a formula is replaced with a plain value",
            );
        }
        return output;
    }
    match view.state {
        CalculationState::Circular => add(
            "формула ссылается сама на себя",
            "the formula refers to itself",
        ),
        CalculationState::Unsupported(_) => add(
            "эту функцию программа не вычисляет",
            "this function is not evaluated here",
        ),
        CalculationState::Stale => add("итог ещё не посчитан", "the result is not calculated yet"),
        CalculationState::Current => {
            if let ro_calc::Value::Error(kind) = &view.value {
                let code = kind.code();
                output.push(tr!(
                    language,
                    "формула даёт ошибку {code}",
                    "the formula returns the error {code}"
                ));
            }
        }
    }
    // Адреса ссылок и сравнение с соседями раскрывают части скрытой формулы.
    if book.hides_formula(key) {
        return output;
    }
    let blanks = book.book.precedents_of(key).iter();
    let blanks = blanks.filter(|area| occupied(book, area.sheet, Some(area.range)).is_empty());
    let blanks: Vec<String> = blanks
        .take(MAX_BLANKS)
        .map(|area| address(book, area))
        .collect();
    if !blanks.is_empty() {
        let blanks = blanks.join(", ");
        output.push(tr!(
            language,
            "формула читает пустое место: {blanks}",
            "the formula reads an empty place: {blanks}"
        ));
    }
    if stands_out(book, key) {
        output.push(
            language
                .pick(
                    "формулы рядом устроены иначе",
                    "the formulas next to it are built differently",
                )
                .to_owned(),
        );
    }
    output
}

fn address(book: &Workbook, area: &Area) -> String {
    let start = book.address(CellKey::new(area.sheet, area.range.start));
    match area.range.is_single() {
        true => start,
        false => format!("{start}:{}", area.range.end),
    }
}

/// Соседи с двух сторон совпадают между собой, а эта формула от них отличается.
fn stands_out(book: &Workbook, key: CellKey) -> bool {
    let shape = |row: Option<u32>, column: Option<u32>| {
        let cell = Cell::new(row?, column?);
        let formula = book.book.view(CellKey::new(key.sheet, cell)).formula?;
        let style = PrintStyle {
            references: RefStyle::R1C1,
            origin: cell,
            ..PrintStyle::display(Language::English)
        };
        Some(print(&formula.expr, style))
    };
    let Cell { row, column } = key.cell;
    let own = shape(Some(row), Some(column));
    let differs = |before: Option<String>, after: Option<String>| {
        before.is_some() && before == after && before != own
    };
    let vertical = differs(
        shape(row.checked_sub(1), Some(column)),
        shape(row.checked_add(1), Some(column)),
    );
    let level = differs(
        shape(Some(row), column.checked_sub(1)),
        shape(Some(row), column.checked_add(1)),
    );
    vertical || level
}
