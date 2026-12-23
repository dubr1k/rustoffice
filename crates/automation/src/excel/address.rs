//! Адреса: разбор записи макроса и обратная запись.

use ro_basic::Fault;
use ro_basic::value::Value;
use ro_calc::syntax::{PrintStyle, RefStyle, parse, print, quote_sheet};
use ro_calc::{
    Cell, CellKey, Formula, FormulaKind, MAX_COLUMNS, MAX_ROWS, Range, SheetId, column_name,
};
use ro_i18n::{Language, Phrase};

use super::Excel;
use super::thing::{Thing, Unit, Zone};

const UNKNOWN: Phrase = Phrase::new(
    "не удалось найти диапазон с таким адресом или именем",
    "there is no range with this address or name",
);

/// Диапазон для общих операций: `B:C` у целых столбцов, `3:5` у целых строк.
pub(crate) fn short(range: Range) -> String {
    if range.rows() == MAX_ROWS {
        let (first, last) = (range.start.column, range.end.column);
        return format!("{}:{}", column_name(first), column_name(last));
    }
    if range.columns() == MAX_COLUMNS {
        return format!("{}:{}", range.start.row + 1, range.end.row + 1);
    }
    range.to_string()
}

/// Адрес со знаками `$`, как его отдаёт `Address`.
pub(super) fn fixed(range: Range, is_row_fixed: bool, is_column_fixed: bool) -> String {
    let row = |row: u32| {
        let mark = if is_row_fixed { "$" } else { "" };
        format!("{mark}{}", row + 1)
    };
    let column = |column: u32| {
        let mark = if is_column_fixed { "$" } else { "" };
        format!("{mark}{}", column_name(column))
    };
    let (start, end) = (range.start, range.end);
    if range.rows() == MAX_ROWS {
        return format!("{}:{}", column(start.column), column(end.column));
    }
    if range.columns() == MAX_COLUMNS {
        return format!("{}:{}", row(start.row), row(end.row));
    }
    let cell = |cell: Cell| format!("{}{}", column(cell.column), row(cell.row));
    match range.is_single() {
        true => cell(start),
        false => format!("{}:{}", cell(start), cell(end)),
    }
}

/// Адрес R1C1. Относительные числа отсчитываются от `home`.
pub(super) fn numbered(
    range: Range,
    (is_row_fixed, is_column_fixed): (bool, bool),
    home: Cell,
) -> String {
    let part = |mark: char, at: u32, is_fixed: bool, home: u32| {
        let gap = i64::from(at) - i64::from(home);
        match (is_fixed, gap) {
            (true, _) => format!("{mark}{}", at + 1),
            (false, 0) => mark.to_string(),
            (false, gap) => format!("{mark}[{gap}]"),
        }
    };
    let row = |at: u32| part('R', at, is_row_fixed, home.row);
    let column = |at: u32| part('C', at, is_column_fixed, home.column);
    let (start, end) = (range.start, range.end);
    let pair = |first: String, last: String| match first == last {
        true => first,
        false => format!("{first}:{last}"),
    };
    if range.rows() == MAX_ROWS {
        return pair(column(start.column), column(end.column));
    }
    if range.columns() == MAX_COLUMNS {
        return pair(row(start.row), row(end.row));
    }
    let cell = |cell: Cell| row(cell.row) + &column(cell.column);
    pair(cell(start), cell(end))
}

/// Делит список адресов по запятым вне кавычек.
fn pieces(text: &str) -> Vec<&str> {
    let (mut output, mut start, mut is_quoted) = (Vec::new(), 0, false);
    for (at, letter) in text.char_indices() {
        match letter {
            '\'' => is_quoted = !is_quoted,
            ',' if !is_quoted => {
                output.push(text[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    output.push(text[start..].trim());
    output
}

impl Excel {
    /// Полный адрес для общих операций.
    pub(super) fn address(&self, sheet: SheetId, range: Range) -> String {
        format!("{}!{}", quote_sheet(self.sheet_name(sheet)), short(range))
    }

    /// Диапазон по записи: адрес, несколько адресов, имя или ссылка таблицы.
    pub(super) fn named(&self, text: &str, home: SheetId) -> Result<Zone, Fault> {
        let text = text.trim();
        let unknown = || Fault::host(format!("{}: «{text}»", UNKNOWN.get(self.language)));
        let mut found: Option<Zone> = None;
        for piece in pieces(text) {
            let (sheet, ranges) = match self.book().parse_range(piece, home) {
                Some((sheet, range)) => (sheet, vec![range]),
                None => self.reference(piece, home).ok_or_else(unknown)?,
            };
            match &mut found {
                None => {
                    let zone = self.zone(sheet, ranges[0]);
                    found = Some(zone.with(ranges, Unit::Cells));
                }
                // Диапазон не выходит за один лист.
                Some(zone) if zone.sheet == sheet => zone.ranges.extend(ranges),
                Some(_) => return Err(unknown()),
            }
        }
        found.ok_or_else(unknown)
    }

    /// Ссылка, которую разбирает движок формул: имя, таблица, `OFFSET`.
    fn reference(&self, text: &str, home: SheetId) -> Option<(SheetId, Vec<Range>)> {
        let origin = Cell::default();
        let formula = Formula::parse(text, Language::English, FormulaKind::Dynamic, origin).ok()?;
        let home = CellKey::new(home, origin);
        let areas = self.book().book.areas(&formula, home)?;
        let sheet = areas.first()?.sheet;
        let ranges = areas.iter().filter(|own| own.sheet == sheet);
        Some((sheet, ranges.map(|own| own.range).collect()))
    }

    /// `Evaluate` и `[A1]`: ссылка становится диапазоном, остальное считается.
    pub(super) fn evaluate(&self, text: &str, home: SheetId) -> Result<Value, Fault> {
        if let Ok(zone) = self.named(text, home) {
            return Ok(Thing::Range(zone).value());
        }
        let origin = Cell::default();
        let formula = Formula::parse(text, Language::English, FormulaKind::Dynamic, origin);
        // Запись с ошибкой даёт значение ошибки, а не остановку.
        let Ok(formula) = formula else {
            return Ok(super::cells::error(ro_calc::ErrorKind::Name));
        };
        let value = self
            .book()
            .book
            .calculate(&formula, CellKey::new(home, origin));
        Ok(super::cells::from_cell(&value))
    }

    /// Формула R1C1 в обычной записи и обратно.
    pub(super) fn numbered_formula(&self, text: &str, home: Cell) -> Result<String, Fault> {
        let expr = parse(text, Language::English, RefStyle::R1C1, home);
        let expr = expr.map_err(|error| {
            let error = ro_commands::CommandError::invalid(&error);
            crate::suite::refused(&error, self.language)
        })?;
        let style = PrintStyle {
            origin: home,
            ..PrintStyle::display(Language::English)
        };
        Ok(format!("={}", print(&expr, style)))
    }

    pub(super) fn to_numbered(&self, formula: &Formula, home: Cell) -> String {
        let style = PrintStyle {
            origin: home,
            references: RefStyle::R1C1,
            ..PrintStyle::display(Language::English)
        };
        format!("={}", print(&formula.expr, style))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_written_like_in_excel() {
        let range = |text: &str| Range::parse(text).unwrap();
        assert_eq!(fixed(range("A1:B2"), true, true), "$A$1:$B$2");
        assert_eq!(fixed(range("B:C"), true, false), "B:C");
        assert_eq!(fixed(range("3:5"), true, true), "$3:$5");
        assert_eq!(short(range("3:5")), "3:5");
        let home = Cell::new(1, 1);
        assert_eq!(numbered(range("A1"), (true, true), home), "R1C1");
        assert_eq!(
            numbered(range("A2:B3"), (false, false), home),
            "RC[-1]:R[1]C"
        );
    }

    #[test]
    fn commas_in_sheet_names_do_not_split_the_list() {
        assert_eq!(pieces("A1, 'x, y'!B2"), ["A1", "'x, y'!B2"]);
    }
}
