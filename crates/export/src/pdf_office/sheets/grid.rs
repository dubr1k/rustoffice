//! Привязка ячеек к шапке и типизация только подтверждённых столбцов.
//! При слабой геометрии остаются общие границы строк и все исходные значения.

use ro_calc::{Cell, SheetId};
use ro_pdf::{Rect, TextFragment};
use ro_sheets::{HorizontalAlign, Operation, Selection, SheetsSession};

use super::{LIMIT, MAX_FRAGMENTS, boundaries, number};
use crate::ExportError;

pub(super) struct Grid {
    pub columns: usize,
    pub places: Vec<Vec<usize>>,
    pub heading: Option<usize>,
    pub title: bool,
    numeric: Vec<bool>,
    end: usize,
}

fn identifier(label: &str) -> bool {
    label.contains(['№', '#'])
        || label
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| {
                matches!(
                    word,
                    "id" | "sku"
                        | "number"
                        | "no"
                        | "iban"
                        | "barcode"
                        | "штрихкод"
                        | "code"
                        | "phone"
                        | "zip"
                        | "account"
                        | "номер"
                        | "код"
                        | "инн"
                        | "кпп"
                        | "снилс"
                        | "огрн"
                        | "телефон"
                        | "индекс"
                        | "артикул"
                        | "дата"
                        | "date"
                )
            })
}

fn amount(label: &str) -> bool {
    label
        .to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .any(|word| {
            matches!(
                word,
                "сумма"
                    | "цена"
                    | "стоимость"
                    | "количество"
                    | "итого"
                    | "вес"
                    | "qty"
                    | "quantity"
                    | "count"
                    | "cost"
                    | "price"
                    | "amount"
                    | "sum"
                    | "total"
            )
        })
}

fn heading(row: &[TextFragment]) -> bool {
    row.iter().all(|cell| {
        let s = &cell.text;
        !s.starts_with(['=', '+', '-', '@'])
            && s.encode_utf16().count() <= 255
            && (s.chars().any(char::is_alphabetic) || s.contains(['№', '#']))
    })
}

fn middle(rect: Rect) -> f32 {
    rect.x + rect.width * 0.5
}

// Узкая сумма может стоять у правого края заголовка. Сравниваем и левый,
// и правый края, и центры. Кандидатов ищем только рядом с данной ячейкой.
fn nearest(headers: &[TextFragment], rect: Rect) -> usize {
    let edge = headers.partition_point(|h| middle(h.rect) < middle(rect));
    let score = |index: usize| {
        let h = headers[index].rect;
        (h.x - rect.x)
            .abs()
            .min((h.right() - rect.right()).abs())
            .min((middle(h) - middle(rect)).abs())
    };
    if edge == headers.len() || (edge != 0 && score(edge - 1) <= score(edge)) {
        edge - 1
    } else {
        edge
    }
}

fn aligned(rows: &[Vec<TextFragment>], start: usize) -> Option<Vec<Vec<usize>>> {
    let headers = &rows[start];
    let mut places = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let indices: Vec<_> = if i < start {
            vec![0]
        } else if row.len() == headers.len() {
            (0..row.len()).collect()
        } else {
            row.iter().map(|cell| nearest(headers, cell.rect)).collect()
        };
        // Не перезаписываем соседей, даже если исходник не похож на сетку.
        if indices.windows(2).any(|p| p[0] >= p[1]) {
            return None;
        }
        places.push(indices);
    }
    Some(places)
}

impl Grid {
    pub fn infer(rows: &[Vec<TextFragment>]) -> Result<Self, ExportError> {
        let first = rows.iter().position(|row| row.len() >= 2).unwrap_or(0);
        let width = rows[first].len();
        let body = &rows[first + 1..];
        let header =
            (width > 1 || amount(&rows[first][0].text) || identifier(&rows[first][0].text))
                && heading(&rows[first])
                && !body.is_empty()
                && body.iter().all(|row| row.len() <= width)
                && body
                    .iter()
                    .flatten()
                    .any(|cell| number::parse(&cell.text).is_some());
        let mapped = if header { aligned(rows, first) } else { None };
        let (heading, columns, places) = match mapped {
            Some(places) => (Some(first), width, places),
            None => {
                let borders = boundaries(rows);
                let places = rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|cell| borders.partition_point(|&line| line <= cell.rect.x))
                            .collect()
                    })
                    .collect();
                (None, borders.len() + 1, places)
            }
        };
        if columns > ro_calc::MAX_COLUMNS as usize {
            return Err(ExportError::PdfText(LIMIT));
        }
        let title = heading == Some(1) && columns > 1 && {
            let rect = rows[0][0].rect;
            let left = rows[1][0].rect;
            let span = left.union(&rows[1][columns - 1].rect);
            rect.height > left.height * 1.1
                && (middle(rect) - middle(span)).abs() <= span.width * 0.12
        };
        let start = heading.map_or(0, |row| row + 1);
        let mut end = rows.len();
        while end > start
            && rows[end - 1].len() == 1
            && number::parse(&rows[end - 1][0].text).is_none()
        {
            end -= 1;
        }
        let mut counts = vec![(0usize, 0usize); columns];
        for i in start..end {
            for (cell, &col) in rows[i].iter().zip(&places[i]) {
                let (numbers, total) = &mut counts[col];
                *total += 1;
                *numbers += usize::from(number::parse(&cell.text).is_some());
            }
        }
        let numeric = counts
            .into_iter()
            .enumerate()
            .map(|(col, (numbers, total))| {
                let label = heading.map_or("", |row| rows[row][col].text.as_str());
                !identifier(label)
                    && numbers > 0
                    && (amount(label) || (numbers >= 2 && numbers * 2 > total))
            })
            .collect();
        Ok(Self {
            columns,
            places,
            heading,
            title,
            numeric,
            end,
        })
    }

    pub fn number(&self, row: usize, column: usize, text: &str) -> Option<number::Number> {
        if row >= self.end || self.heading.is_some_and(|head| row <= head) || !self.numeric[column]
        {
            return None;
        }
        number::parse(text)
    }

    pub fn decorate(&self, session: &mut SheetsSession, sheet: SheetId) -> Result<(), ExportError> {
        let Some(row) = self.heading else {
            return Ok(());
        };
        let area = |start: usize, end: usize| Selection {
            sheet,
            active: Cell::new(start as u32, 0),
            anchor: Cell::new(end as u32, (self.columns - 1) as u32),
        };
        if self.title {
            let range = area(0, 0);
            let edit = session
                .model()
                .merge(&range, false)
                .map_err(ExportError::Sheets)?;
            session.commit(edit).map_err(ExportError::Sheets)?;
            let style = session
                .model()
                .restyle(&range, |format| {
                    format.bold = true;
                    format.horizontal = HorizontalAlign::Center;
                })
                .map_err(ExportError::Sheets)?;
            session.commit(style).map_err(ExportError::Sheets)?;
        }
        // add_table может заменять одинаковые заголовки уникальными.
        // В таком случае оставляем подписи без переименования и без фильтра.
        if self.columns > 1
            && self.end > row + 1
            && (self.end - row) * self.columns <= MAX_FRAGMENTS
            && let Ok(edit) =
                session
                    .model()
                    .add_table(&area(row, self.end - 1), None, Some(true), None)
            && !edit
                .operations
                .iter()
                .any(|op| matches!(op, Operation::SetCell { .. }))
        {
            session.commit(edit).map_err(ExportError::Sheets)?;
        } else {
            let style = session
                .model()
                .restyle(&area(row, row), |format| format.bold = true)
                .map_err(ExportError::Sheets)?;
            session.commit(style).map_err(ExportError::Sheets)?;
        }
        Ok(())
    }
}
