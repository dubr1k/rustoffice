//! Объекты Excel, на которые держит ссылки код макроса.

use ro_basic::value::{Foreign, Value};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_sheets::ChartId;

/// Что считает диапазон своими элементами.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Cells,
    Rows,
    Columns,
}

/// Объект `Range`: одна или несколько областей листа.
#[derive(Debug, Clone)]
pub(super) struct Zone {
    pub sheet: SheetId,
    /// Хотя бы одна область.
    pub ranges: Vec<Range>,
    pub unit: Unit,
    /// Сколько правок структуры книга уже пережила к созданию объекта. По ним
    /// адрес догоняет вставленные и удалённые строки.
    pub age: usize,
}

impl PartialEq for Zone {
    fn eq(&self, other: &Self) -> bool {
        self.sheet == other.sheet && self.ranges == other.ranges
    }
}

/// Ячейка со сдвигом. `None` — за краем листа.
pub(super) fn moved(cell: Cell, rows: i64, columns: i64) -> Option<Cell> {
    let row = u32::try_from(i64::from(cell.row).checked_add(rows)?).ok()?;
    let column = u32::try_from(i64::from(cell.column).checked_add(columns)?).ok()?;
    (row < MAX_ROWS && column < MAX_COLUMNS).then(|| Cell::new(row, column))
}

impl Zone {
    pub fn first(&self) -> Range {
        self.ranges[0]
    }

    /// Левая верхняя ячейка первой области.
    pub fn key(&self) -> CellKey {
        CellKey::new(self.sheet, self.first().start)
    }

    pub fn is_single(&self) -> bool {
        self.ranges.len() == 1 && self.first().is_single()
    }

    /// Та же часть листа с другим счётом элементов.
    pub fn by(&self, unit: Unit) -> Self {
        Self {
            unit,
            ..self.clone()
        }
    }

    pub fn with(&self, ranges: Vec<Range>, unit: Unit) -> Self {
        Self {
            ranges,
            unit,
            ..self.clone()
        }
    }

    pub fn count(&self) -> u64 {
        match self.unit {
            Unit::Cells => {
                let own = self.ranges.iter();
                own.map(|own| u64::from(own.rows()) * u64::from(own.columns()))
                    .sum()
            }
            Unit::Rows => u64::from(self.first().rows()),
            Unit::Columns => u64::from(self.first().columns()),
        }
    }

    /// Элемент с номером от единицы. Номер может выйти за диапазон: Excel
    /// отсчитывает его дальше по листу.
    pub fn item(&self, index: i64) -> Option<Self> {
        let own = self.first();
        let index = index.checked_sub(1)?;
        let range = match self.unit {
            Unit::Cells => {
                let width = i64::from(own.columns());
                let (row, column) = (index.div_euclid(width), index.rem_euclid(width));
                Range::cell(moved(own.start, row, column)?)
            }
            Unit::Rows => {
                let start = moved(own.start, index, 0)?;
                Range::new(start, Cell::new(start.row, own.end.column))
            }
            Unit::Columns => {
                let start = moved(own.start, 0, index)?;
                Range::new(start, Cell::new(own.end.row, start.column))
            }
        };
        Some(self.with(vec![range], self.unit))
    }

    /// Ячейка по номерам строки и столбца от угла диапазона.
    pub fn cell(&self, row: i64, column: i64) -> Option<Self> {
        let (row, column) = (row.checked_sub(1)?, column.checked_sub(1)?);
        let cell = moved(self.first().start, row, column)?;
        Some(self.with(vec![Range::cell(cell)], Unit::Cells))
    }
}

/// Рёбра диапазона для `Borders(xlEdgeLeft)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    /// Все линии: `Borders` без номера.
    All,
    Left,
    Right,
    Top,
    Bottom,
    /// Внутренние вертикальные и горизонтальные линии.
    Vertical,
    Horizontal,
    /// Диагонали: модель их не хранит, но макросы часто их снимают.
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Thing {
    Application,
    /// `Application.WorksheetFunction`.
    Function,
    Books,
    Book,
    Window,
    Sheets,
    Sheet(SheetId),
    Range(Zone),
    Areas(Zone),
    Font(Zone),
    Interior(Zone),
    Borders(Zone, Edge),
    Validation(Zone),
    Conditions(Zone),
    Condition(SheetId, usize),
    /// Заливка и шрифт правила условного форматирования.
    ConditionLook(SheetId, usize, bool),
    Links(Zone),
    /// Ссылка по первой ячейке её области.
    Link(CellKey),
    Names,
    Name(String),
    Comments(SheetId),
    Comment(CellKey),
    Tables(SheetId),
    Table(String),
    TableRows(String),
    TableRow(String, usize),
    TableColumns(String),
    TableColumn(String, usize),
    Page(SheetId),
    Shapes(SheetId),
    Charts(SheetId),
    /// `ChartObject` и его `Chart`.
    Holder(SheetId, ChartId),
    Chart(SheetId, ChartId),
    ChartTitle(SheetId, ChartId),
    Legend(SheetId, ChartId),
    /// Ось диаграммы и её название. `true` — ось категорий.
    Axis(SheetId, ChartId, bool),
    SeriesList(SheetId, ChartId),
    Series(SheetId, ChartId, usize),
    Filter(SheetId),
}

impl Foreign for Thing {
    fn class(&self) -> &str {
        match self {
            Self::Application => "Application",
            Self::Function => "WorksheetFunction",
            Self::Books => "Workbooks",
            Self::Book => "Workbook",
            Self::Window => "Window",
            Self::Sheets => "Sheets",
            Self::Sheet(_) => "Worksheet",
            Self::Range(_) => "Range",
            Self::Areas(_) => "Areas",
            Self::Font(_) | Self::ConditionLook(_, _, false) => "Font",
            Self::Interior(_) | Self::ConditionLook(_, _, true) => "Interior",
            Self::Borders(_, Edge::All) => "Borders",
            Self::Borders(..) => "Border",
            Self::Validation(_) => "Validation",
            Self::Conditions(_) => "FormatConditions",
            Self::Condition(..) => "FormatCondition",
            Self::Links(_) => "Hyperlinks",
            Self::Link(_) => "Hyperlink",
            Self::Names => "Names",
            Self::Name(_) => "Name",
            Self::Comments(_) => "Comments",
            Self::Comment(_) => "Comment",
            Self::Tables(_) => "ListObjects",
            Self::Table(_) => "ListObject",
            Self::TableRows(_) => "ListRows",
            Self::TableRow(..) => "ListRow",
            Self::TableColumns(_) => "ListColumns",
            Self::TableColumn(..) => "ListColumn",
            Self::Page(_) => "PageSetup",
            Self::Shapes(_) => "Shapes",
            Self::Charts(_) => "ChartObjects",
            Self::Holder(..) => "ChartObject",
            Self::Chart(..) => "Chart",
            Self::ChartTitle(..) => "ChartTitle",
            Self::Legend(..) => "Legend",
            Self::Axis(..) => "Axis",
            Self::SeriesList(..) => "SeriesCollection",
            Self::Series(..) => "Series",
            Self::Filter(_) => "AutoFilter",
        }
    }

    fn is_same(&self, other: &dyn Foreign) -> bool {
        let other: &dyn std::any::Any = other;
        other.downcast_ref::<Self>() == Some(self)
    }
}

impl Thing {
    pub fn value(self) -> Value {
        Value::object(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(text: &str, unit: Unit) -> Zone {
        Zone {
            sheet: SheetId(1),
            ranges: vec![Range::parse(text).unwrap()],
            unit,
            age: 0,
        }
    }

    #[test]
    fn items_are_counted_like_in_excel() {
        let shown = |zone: Option<Zone>| zone.map(|own| own.first().to_string());
        let own = zone("B2:C3", Unit::Cells);
        assert_eq!(own.count(), 4);
        assert_eq!(shown(own.item(3)), Some("B3".to_owned()));
        // Номер за концом диапазона продолжает счёт ниже.
        assert_eq!(shown(own.item(5)), Some("B4".to_owned()));
        assert_eq!(shown(own.cell(0, 1)), Some("B1".to_owned()));
        assert_eq!(shown(own.cell(-1, 1)), None);
        assert_eq!(shown(own.by(Unit::Rows).item(2)), Some("B3:C3".to_owned()));
        assert_eq!(own.by(Unit::Columns).count(), 2);
    }
}
