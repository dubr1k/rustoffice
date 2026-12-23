use std::fmt;

/// Пределы листа Excel.
pub const MAX_ROWS: u32 = 1_048_576;
pub const MAX_COLUMNS: u32 = 16_384;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct SheetId(pub u32);

/// Ячейка на листе. Строки и столбцы считаются с нуля.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Cell {
    pub row: u32,
    pub column: u32,
}

impl Cell {
    pub fn new(row: u32, column: u32) -> Self {
        Self { row, column }
    }

    /// Разбирает адрес вида `B7` или `$B$7`.
    pub fn parse(text: &str) -> Option<Self> {
        let clean: String = text.chars().filter(|c| *c != '$').collect();
        let split = clean.find(|c: char| c.is_ascii_digit())?;
        let column = parse_column(&clean[..split])?;
        let row: u32 = clean[split..].parse().ok()?;
        (clean[split..].bytes().all(|b| b.is_ascii_digit()) && (1..=MAX_ROWS).contains(&row))
            .then(|| Self::new(row - 1, column))
    }
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", column_name(self.column), self.row + 1)
    }
}

/// Прямоугольник ячеек, границы включены.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Range {
    pub start: Cell,
    pub end: Cell,
}

impl Range {
    pub fn new(a: Cell, b: Cell) -> Self {
        Self {
            start: Cell::new(a.row.min(b.row), a.column.min(b.column)),
            end: Cell::new(a.row.max(b.row), a.column.max(b.column)),
        }
    }

    pub fn cell(cell: Cell) -> Self {
        Self {
            start: cell,
            end: cell,
        }
    }

    /// Разбирает `A1`, `A1:C3`, `A:C` и `1:3`.
    pub fn parse(text: &str) -> Option<Self> {
        let Some((a, b)) = text.split_once(':') else {
            return Cell::parse(text).map(Self::cell);
        };
        if let (Some(a), Some(b)) = (Cell::parse(a), Cell::parse(b)) {
            return Some(Self::new(a, b));
        }
        let (a, b) = (a.trim_start_matches('$'), b.trim_start_matches('$'));
        if let (Some(a), Some(b)) = (parse_column(a), parse_column(b)) {
            return Some(Self::new(Cell::new(0, a), Cell::new(MAX_ROWS - 1, b)));
        }
        let row = |text: &str| {
            text.parse::<u32>()
                .ok()
                .filter(|r| (1..=MAX_ROWS).contains(r))
        };
        Some(Self::new(
            Cell::new(row(a)? - 1, 0),
            Cell::new(row(b)? - 1, MAX_COLUMNS - 1),
        ))
    }

    pub fn rows(&self) -> u32 {
        self.end.row - self.start.row + 1
    }

    pub fn columns(&self) -> u32 {
        self.end.column - self.start.column + 1
    }

    pub fn is_single(&self) -> bool {
        self.start == self.end
    }

    pub fn contains(&self, cell: Cell) -> bool {
        (self.start.row..=self.end.row).contains(&cell.row)
            && (self.start.column..=self.end.column).contains(&cell.column)
    }

    pub fn intersection(&self, other: &Range) -> Option<Range> {
        let start = Cell::new(
            self.start.row.max(other.start.row),
            self.start.column.max(other.start.column),
        );
        let end = Cell::new(
            self.end.row.min(other.end.row),
            self.end.column.min(other.end.column),
        );
        (start.row <= end.row && start.column <= end.column).then_some(Range { start, end })
    }

    pub fn cells(self) -> impl Iterator<Item = Cell> {
        (self.start.row..=self.end.row).flat_map(move |row| {
            (self.start.column..=self.end.column).map(move |column| Cell::new(row, column))
        })
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_single() {
            self.start.fmt(f)
        } else {
            write!(f, "{}:{}", self.start, self.end)
        }
    }
}

/// Область на конкретном листе или на нескольких подряд идущих листах.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Area {
    pub sheet: SheetId,
    pub range: Range,
}

impl Area {
    pub fn new(sheet: SheetId, range: Range) -> Self {
        Self { sheet, range }
    }
}

/// Ячейка книги.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct CellKey {
    pub sheet: SheetId,
    pub cell: Cell,
}

impl CellKey {
    pub fn new(sheet: SheetId, cell: Cell) -> Self {
        Self { sheet, cell }
    }
}

pub fn column_name(mut column: u32) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (column % 26) as u8);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.reverse();
    String::from_utf8_lossy(&letters).into_owned()
}

pub fn parse_column(text: &str) -> Option<u32> {
    if text.is_empty() || text.len() > 3 {
        return None;
    }
    let mut value = 0u32;
    for byte in text.bytes() {
        if !byte.is_ascii_alphabetic() {
            return None;
        }
        value = value * 26 + u32::from(byte.to_ascii_uppercase() - b'A') + 1;
    }
    (value <= MAX_COLUMNS).then(|| value - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_columns() {
        for (index, name) in [
            (0, "A"),
            (25, "Z"),
            (26, "AA"),
            (701, "ZZ"),
            (702, "AAA"),
            (16383, "XFD"),
        ] {
            assert_eq!(column_name(index), name);
            assert_eq!(parse_column(name), Some(index));
        }
        assert_eq!(parse_column("XFE"), None);
    }

    #[test]
    fn parses_ranges() {
        assert_eq!(Range::parse("$C$3:A1").unwrap().to_string(), "A1:C3");
        assert_eq!(Range::parse("B:C").unwrap().rows(), MAX_ROWS);
        assert_eq!(Range::parse("2:3").unwrap().columns(), MAX_COLUMNS);
        assert_eq!(Range::parse("A0"), None);
        assert_eq!(Range::parse("A1048577"), None);
        assert_eq!(Range::parse("A1B"), None);
    }
}
