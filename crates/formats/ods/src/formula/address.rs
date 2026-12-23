//! Адреса ячеек: `$'Мой лист'.$A$1:.B2` и `'Мой лист'!$A$1:B2`.

use ro_calc::syntax::{Axis, BinaryOp, Corner, Expr, RangeRef, SheetSpec, quote_sheet};
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range, column_name, parse_column};

fn corner_text(corner: &Corner) -> String {
    let mark = |axis: &Axis| if axis.absolute { "$" } else { "" };
    let column = corner.column.as_ref();
    let column = column.map(|axis| format!("{}{}", mark(axis), column_name(axis.index)));
    let row = corner.row.as_ref();
    let row = row.map(|axis| format!("{}{}", mark(axis), axis.index + 1));
    column.unwrap_or_default() + &row.unwrap_or_default()
}

/// Имя листа. В OpenFormula кавычки нужны всему, кроме простых имён.
pub(crate) fn sheet_text(name: &str) -> String {
    let is_plain = name
        .chars()
        .all(|symbol| symbol.is_alphanumeric() || symbol == '_')
        && !name.starts_with(|symbol: char| symbol.is_ascii_digit());
    match is_plain && !name.is_empty() {
        true => name.to_owned(),
        false => format!("'{}'", name.replace('\'', "''")),
    }
}

/// Адрес без квадратных скобок. Ссылок на другие книги не бывает: `None`.
pub(super) fn reference(reference: &RangeRef) -> Option<String> {
    let mut end = reference.end;
    // Целая строка и столбец всегда записываются двумя краями.
    if end.is_none() && (reference.start.row.is_none() || reference.start.column.is_none()) {
        end = Some(reference.start);
    }
    let (mut first, mut last) = (String::new(), None);
    if let Some(sheets) = &reference.sheets {
        if sheets.book.is_some() || sheets.first.is_empty() {
            return None;
        }
        first = format!("${}", sheet_text(&sheets.first));
        last = sheets
            .last
            .as_ref()
            .map(|name| format!("${}", sheet_text(name)));
    }
    if last.is_some() && end.is_none() {
        end = Some(reference.start);
    }
    let mut output = format!("{first}.{}", corner_text(&reference.start));
    if let Some(end) = end {
        output += &format!(":{}.{}", last.unwrap_or_default(), corner_text(&end));
    }
    Some(output)
}

/// Половина адреса: лист и угол.
struct Half {
    sheet: Option<String>,
    corner: Corner,
}

/// Отделяет имя листа. Возвращает его и остаток после точки.
fn sheet(text: &str) -> Option<(Option<String>, &str)> {
    let text = text.strip_prefix('$').unwrap_or(text);
    if let Some(rest) = text.strip_prefix('\'') {
        let mut name = String::new();
        let mut symbols = rest.char_indices().peekable();
        while let Some((at, symbol)) = symbols.next() {
            if symbol != '\'' {
                name.push(symbol);
            } else if symbols.next_if(|(_, next)| *next == '\'').is_some() {
                name.push('\'');
            } else {
                return Some((Some(name), rest[at + 1..].strip_prefix('.')?));
            }
        }
        return None;
    }
    let (name, rest) = text.rsplit_once('.')?;
    Some(((!name.is_empty()).then(|| name.to_owned()), rest))
}

fn corner(text: &str) -> Option<Corner> {
    let axis = |text: &mut &str, is_column: bool| -> Option<Option<Axis>> {
        let rest = text.strip_prefix('$');
        let absolute = rest.is_some();
        let body = rest.unwrap_or(text);
        let is_own = |symbol: char| match is_column {
            true => symbol.is_ascii_alphabetic(),
            false => symbol.is_ascii_digit(),
        };
        let end = body.find(|symbol| !is_own(symbol)).unwrap_or(body.len());
        if end == 0 {
            return Some(None);
        }
        let (own, rest) = body.split_at(end);
        *text = rest;
        let index = match is_column {
            true => parse_column(own).filter(|index| *index < MAX_COLUMNS)?,
            false => {
                let row: u32 = own.parse().ok()?;
                row.checked_sub(1).filter(|row| *row < MAX_ROWS)?
            }
        };
        Some(Some(Axis { index, absolute }))
    };
    let mut rest = text;
    let column = axis(&mut rest, true)?;
    let row = axis(&mut rest, false)?;
    (rest.is_empty() && (column.is_some() || row.is_some())).then_some(Corner { row, column })
}

fn half(text: &str) -> Option<Half> {
    let (sheet, rest) = sheet(text).or_else(|| {
        // Второй угол иногда записан без точки: `Лист1.A1:B2`.
        (!text.contains(['.', '\''])).then_some((None, text))
    })?;
    Some(Half {
        sheet,
        corner: corner(rest)?,
    })
}

/// Место двоеточия между углами. Внутри имени листа в кавычках оно ничего не
/// значит.
fn split(text: &str) -> (&str, Option<&str>) {
    let mut is_quoted = false;
    for (at, symbol) in text.char_indices() {
        match symbol {
            '\'' => is_quoted = !is_quoted,
            ':' if !is_quoted => return (&text[..at], Some(&text[at + 1..])),
            _ => {}
        }
    }
    (text, None)
}

/// Разбирает адрес без квадратных скобок.
pub(super) fn parse(text: &str) -> Option<RangeRef> {
    let (first, last) = split(text.trim());
    let first = half(first)?;
    let last = match last {
        Some(last) => Some(half(last)?),
        None => None,
    };
    let other = last.as_ref().and_then(|last| last.sheet.clone());
    let sheets = first.sheet.map(|name| SheetSpec {
        book: None,
        last: other.filter(|other| *other != name),
        first: name,
    });
    let mut end = last.map(|last| last.corner);
    if sheets.as_ref().is_some_and(|sheets| sheets.last.is_some()) && end == Some(first.corner) {
        end = None;
    }
    Some(RangeRef {
        sheets,
        start: first.corner,
        end,
    })
}

/// Прямоугольник ссылки. Целые строки и столбцы занимают весь лист.
fn range(reference: &RangeRef) -> Range {
    let end = reference.end.as_ref().unwrap_or(&reference.start);
    let index = |axis: &Option<Axis>, usual: u32| axis.map_or(usual, |axis| axis.index);
    let start = &reference.start;
    Range::new(
        Cell::new(index(&start.row, 0), index(&start.column, 0)),
        Cell::new(
            index(&end.row, MAX_ROWS - 1),
            index(&end.column, MAX_COLUMNS - 1),
        ),
    )
}

/// Адреса через пробел. Пробел внутри кавычек принадлежит имени листа.
fn words(text: &str) -> Vec<&str> {
    let mut is_quoted = false;
    let mut parts = text.split(|symbol: char| {
        is_quoted ^= symbol == '\'';
        symbol == ' ' && !is_quoted
    });
    let mut output: Vec<&str> = parts.by_ref().collect();
    output.retain(|part| !part.is_empty());
    output
}

/// Области из списка адресов вместе с именем листа.
pub(crate) fn ranges(text: &str) -> Vec<(Option<String>, Range)> {
    let known = words(text).into_iter().filter_map(parse);
    known
        .map(|own| {
            let range = range(&own);
            (own.sheets.map(|sheets| sheets.first), range)
        })
        .collect()
}

/// Одна ячейка с листом: `Лист1.B7`.
pub(crate) fn cell(text: &str) -> Option<(Option<String>, Cell)> {
    let (sheet, range) = ranges(text).into_iter().next()?;
    Some((sheet, range.start))
}

/// Область для атрибутов таблицы: `Лист1.A1:Лист1.B2`.
pub(crate) fn range_text(sheet: &str, range: Range) -> String {
    let sheet = sheet_text(sheet);
    match range.is_single() {
        true => format!("{sheet}.{}", range.start),
        false => format!("{sheet}.{}:{sheet}.{}", range.start, range.end),
    }
}

/// Абсолютный адрес Excel для рядов диаграммы: `'Мой лист'!$A$1:$B$2`.
pub(crate) fn to_excel(text: &str) -> Option<String> {
    let fixed = |cell: Cell| format!("${}${}", column_name(cell.column), cell.row + 1);
    let parts: Option<Vec<String>> = ranges(text)
        .into_iter()
        .map(|(sheet, range)| {
            let sheet = quote_sheet(&sheet?);
            Some(match range.is_single() {
                true => format!("{sheet}!{}", fixed(range.start)),
                false => format!("{sheet}!{}:{}", fixed(range.start), fixed(range.end)),
            })
        })
        .collect();
    let parts = parts.filter(|parts| !parts.is_empty())?;
    Some(match &parts[..] {
        [only] => only.clone(),
        all => format!("({})", all.join(",")),
    })
}

/// Адрес OpenDocument для ссылки Excel: `Лист1.$A$1:.$B$2`. Объединение
/// областей записывается через пробел. `None` — это не адрес с листом.
pub(crate) fn from_excel(text: &str) -> Option<String> {
    let text = text.trim();
    let inner = text.strip_prefix('(').and_then(|own| own.strip_suffix(')'));
    let mut output = Vec::new();
    let mut rest = Some(super::parse_plain(inner.unwrap_or(text))?);
    while let Some(expr) = rest.take() {
        let last = match expr {
            Expr::Binary(BinaryOp::Union, left, right) => {
                rest = Some(*left);
                *right
            }
            other => other,
        };
        let Expr::Reference(own) = last else {
            return None;
        };
        own.sheets.as_ref()?;
        output.push(reference(&own)?.trim_start_matches('$').to_owned());
    }
    output.reverse();
    Some(output.join(" "))
}
