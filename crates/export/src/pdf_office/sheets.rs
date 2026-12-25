//! Разбор страниц на строки и столбцы по расположению текста.

mod grid;
mod number;

use ro_calc::{Cell, CellKey, SheetId, Value};
use ro_i18n::Phrase;
use ro_pdf::{Page, Rect, TextFragment};
use ro_sheets::{Content, Operation, SheetsSession, SheetsTransaction};

use super::Pages;
use crate::{ExportError, Format};

// Предел разовой правки Sheets, включая принятые слова OCR.
const MAX_FRAGMENTS: usize = 200_000;
const LIMIT: Phrase = Phrase::new(
    "Таблица не помещается на лист Excel. Выберите меньше страниц или упростите исходную страницу",
    "The table does not fit on an Excel sheet. Select fewer pages or simplify the source page",
);

fn center(rect: Rect) -> f32 {
    rect.y + rect.height / 2.0
}

fn rows(page: &Page) -> Result<Vec<Vec<TextFragment>>, ExportError> {
    let text = page.text.iter().map(|line| (line.rect, line.text.trim()));
    let words = page
        .ocr
        .iter()
        .flat_map(|layer| &layer.words)
        .map(|word| (word.rect, word.text.trim()));
    let mut pieces = Vec::new();
    for (rect, text) in text.chain(words) {
        if text.is_empty()
            || !rect.is_finite()
            || rect.width <= 0.0
            || rect.height <= 0.0
            || !rect.intersects(&page.bounds())
        {
            continue;
        }
        if pieces.len() == MAX_FRAGMENTS {
            return Err(ExportError::PdfText(LIMIT));
        }
        pieces.push((rect, text));
    }
    pieces.sort_by(|a, b| center(a.0).total_cmp(&center(b.0)));
    let mut remaining = pieces.as_mut_slice();
    let mut rows = Vec::new();
    while let Some(&(top, _)) = remaining.first() {
        let count = 1 + remaining
            .iter()
            .skip(1)
            .take_while(|(rect, _)| {
                center(*rect) - center(top) <= 0.5 * top.height.min(rect.height).max(1.0)
            })
            .count();
        let (row, rest) = remaining.split_at_mut(count);
        remaining = rest;
        row.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        let mut cells: Vec<TextFragment> = Vec::new();
        for &(rect, text) in row.iter() {
            if let Some(last) = cells.last_mut()
                && rect.x - last.rect.right() <= 0.75 * rect.height.min(last.rect.height)
            {
                last.text.push(' ');
                last.text.push_str(text);
                last.rect = last.rect.union(&rect);
            } else {
                cells.push(TextFragment {
                    text: text.to_owned(),
                    rect,
                });
            }
        }
        rows.push(cells);
    }
    Ok(rows)
}

/// Пересекающиеся промежутки между ячейками соседних строк задают общую
/// границу столбцов. При пропуске ячейки следующие сохраняют свои номера.
fn boundaries(rows: &[Vec<TextFragment>]) -> Vec<f32> {
    let mut gaps: Vec<_> = rows
        .iter()
        .flat_map(|row| row.windows(2))
        .map(|pair| (pair[0].rect.right(), pair[1].rect.x))
        .collect();
    gaps.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut borders = Vec::new();
    for (start, end) in gaps {
        if borders.last().is_none_or(|&line| line <= start) {
            borders.push(end);
        }
    }
    borders
}

fn fill(
    book: &ro_sheets::Workbook,
    sheet: SheetId,
    rows: &[Vec<TextFragment>],
    grid: Option<&grid::Grid>,
) -> Result<SheetsTransaction, ExportError> {
    let borders = if grid.is_none() {
        boundaries(rows)
    } else {
        Vec::new()
    };
    let columns = grid.map_or(borders.len() + 1, |grid| grid.columns);
    if columns > ro_calc::MAX_COLUMNS as usize {
        return Err(ExportError::PdfText(LIMIT));
    }
    let mut widths = vec![60.0_f64; columns];
    let mut styles = number::Styles::default();
    let mut operations = Vec::new();
    for (row, cells) in rows.iter().enumerate() {
        for (index, cell) in cells.iter().enumerate() {
            let column = match grid {
                Some(grid) => grid.places[row][index],
                None => borders.partition_point(|&line| line <= cell.rect.x),
            };
            let length = cell.text.encode_utf16().count();
            if length > 32_767 {
                return Err(ExportError::PdfText(LIMIT));
            }
            if !grid.is_some_and(|grid| grid.title && row == 0) {
                let padding = if grid.is_some_and(|grid| grid.heading == Some(row)) {
                    32.0
                } else {
                    12.0
                };
                widths[column] = widths[column].max((length as f64 * 6.5 + padding).min(420.0));
            }
            let key = CellKey::new(sheet, Cell::new(row as u32, column as u32));
            // Не передаём строки PDF в разборщик формул, ссылок и дат.
            let value = match grid.and_then(|grid| grid.number(row, column, &cell.text)) {
                Some(number) => {
                    styles.apply(book, key, number, &mut operations);
                    Value::number(number.value)
                }
                None => Value::text(&cell.text),
            };
            let content = Content::Value(value);
            operations.push(Operation::SetCell { key, content });
        }
    }
    for (column, width) in widths.into_iter().enumerate() {
        operations.push(Operation::SetWidth {
            sheet,
            column: column as u32,
            width: Some(width),
        });
    }
    let label = Phrase::new("Текст страницы PDF", "PDF page text");
    Ok(SheetsTransaction::new(label, operations))
}

pub(super) fn build(
    input: &Pages<'_>,
    session: &mut SheetsSession,
) -> Result<Vec<Phrase>, ExportError> {
    let tables = input.order.format == Format::XlsxTable;
    let mut empty = 0;
    for index in 0..input.numbers.len() {
        let page = input.page(index)?;
        let rows = rows(page)?;
        let name = input.label(index);
        let model = session.model();
        let edit = if index == 0 {
            let first = model.first_sheet().ok_or(ExportError::Empty)?;
            model.rename_sheet(first, &name)
        } else {
            model
                .add_sheet(Some(&name), None)
                .map_err(ExportError::Sheets)?
        };
        session.commit(edit).map_err(ExportError::Sheets)?;
        if rows.is_empty() {
            empty += 1;
            continue;
        }
        let sheet = session
            .model()
            .book
            .sheet_by_name(&name)
            .ok_or(ExportError::Empty)?
            .id;
        input.cancel.check()?;
        let grid = if tables {
            Some(grid::Grid::infer(&rows)?)
        } else {
            None
        };
        let edit = fill(session.model(), sheet, &rows, grid.as_ref())?;
        input.cancel.check()?;
        session.commit(edit).map_err(ExportError::Sheets)?;
        if let Some(grid) = grid {
            grid.decorate(session, sheet)?;
        }
    }
    if empty == input.numbers.len() {
        return Err(ExportError::PdfText(Phrase::new(
            "На выбранных страницах нет текста для таблицы. Сначала распознайте сканы и подтвердите результат",
            "The selected pages contain no text for a spreadsheet. Run OCR on scans and confirm the result first",
        )));
    }
    let mut notes = vec![if tables {
        Phrase::new(
            "Каждой странице соответствует лист. Проверьте столбцы и числа. Неоднозначные значения и формулы из PDF остаются текстом. Рисунки не переносятся",
            "Each page has its own sheet. Check columns and numbers. Ambiguous values and formulas from the PDF remain text. Images are omitted",
        )
    } else {
        Phrase::new(
            "Каждой странице соответствует лист. Проверьте столбцы и строки, определённые по расположению текста. Все значения записаны как текст без формул, рисунков и оформления",
            "Each page has its own sheet. Check the columns and rows inferred from text positions. All values are plain text without formulas, images or formatting",
        )
    }];
    if empty > 0 {
        notes.push(Phrase::new(
            "Листы страниц без текста пусты. Для сканов сначала подтвердите распознавание в PDF",
            "Sheets for pages without text are empty. Confirm OCR on scans in the PDF first",
        ));
    }
    Ok(notes)
}
