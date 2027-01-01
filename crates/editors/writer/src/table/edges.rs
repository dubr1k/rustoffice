//! Линии ячеек с учётом стиля таблицы и собственных границ строк и ячеек.
//!
//! Ближе к ячейке — важнее: сама ячейка, часть стиля (первая строка, полоса),
//! исключение строки, прямые границы таблицы и границы стиля.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{Axis, BorderSide, BorderStyle, CellArea};
use crate::{Alignment, CellMargins, Fill, LineSpacing, Table};

/// Одна сторона в том виде, в каком она записана.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Edge {
    /// Сторона не задана, решает следующий источник.
    #[default]
    Unset,
    Hidden,
    Line(BorderStyle),
}

impl Edge {
    /// Линия или её отсутствие, если сторона задана.
    fn known(self) -> Option<Option<BorderStyle>> {
        match self {
            Self::Unset => None,
            Self::Hidden => Some(None),
            Self::Line(style) => Some(Some(style)),
        }
    }
}

/// Стороны в порядке [`BorderSide::ALL`].
pub type Edges = [Edge; 6];

/// Часть таблицы со своим оформлением в стиле. Следующая важнее предыдущей.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum TablePart {
    OddColumns,
    EvenColumns,
    OddRows,
    EvenRows,
    FirstRow,
    LastRow,
    FirstColumn,
    LastColumn,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Заливка и буквы ячейки, которые задаёт стиль таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct CellLook {
    pub fill: Option<Fill>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub color: Option<[u8; 3]>,
    pub alignment: Option<Alignment>,
    pub space_before: Option<i32>,
    pub space_after: Option<i32>,
    /// Без флага и числа сторона наследуется. Явное число, включая ноль,
    /// отключает «авто». DOCX может содержать и флаг, и запасное число.
    #[serde(default)]
    pub auto_before: Option<bool>,
    #[serde(default)]
    pub auto_after: Option<bool>,
    pub line: Option<LineSpacing>,
    #[serde(default)]
    pub contextual: Option<bool>,
}

impl CellLook {
    pub fn over(self, base: Self) -> Self {
        Self {
            fill: self.fill.or(base.fill),
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            color: self.color.or(base.color),
            alignment: self.alignment.or(base.alignment),
            space_before: self.space_before.or(base.space_before),
            space_after: self.space_after.or(base.space_after),
            auto_before: self
                .auto_before
                .or(self.space_before.map(|_| false))
                .or(base.auto_before),
            auto_after: self
                .auto_after
                .or(self.space_after.map(|_| false))
                .or(base.auto_after),
            line: self.line.or(base.line),
            contextual: self.contextual.or(base.contextual),
        }
    }
}

/// Место текста в ячейке, которая выше него.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum CellAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// Границы стиля таблицы вместе с унаследованными.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TableStyle {
    pub edges: Edges,
    pub parts: BTreeMap<TablePart, Edges>,
    pub look: CellLook,
    pub looks: BTreeMap<TablePart, CellLook>,
    /// Сколько строк и столбцов в одной полосе. Ноль означает одну.
    pub bands: [u32; 2],
    /// Общие поля ячеек с учётом цепочки базовых стилей.
    #[serde(default)]
    pub margins: CellMargins,
}

/// Какие части стиля включены у таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct StyleParts {
    pub first_row: bool,
    pub last_row: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub row_bands: bool,
    pub column_bands: bool,
}

/// Всё, что известно о линиях таблицы, кроме полного набора из
/// [`crate::TableBorders`].
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TableEdges {
    /// Изменения в координатах текущей сетки, независимо от исходного образца.
    #[serde(default)]
    pub vertical: BTreeMap<u32, BTreeMap<u32, CellAlign>>,
    /// Прямые границы таблицы, в том числе неполный набор.
    pub own: Edges,
    pub style: Option<Arc<TableStyle>>,
    pub parts: StyleParts,
    /// Исключения строк по номеру строки исходного файла.
    pub rows: BTreeMap<u32, Edges>,
    /// Границы ячеек по строке и столбцу исходного файла.
    pub cells: BTreeMap<(u32, u32), Edges>,
    /// Собственные заливка и место текста ячеек исходного файла.
    pub looks: BTreeMap<(u32, u32), (Option<Fill>, CellAlign)>,
    /// Наименьшая высота строк исходного файла в двадцатых долях пункта.
    pub heights: BTreeMap<u32, u32>,
    /// Поля в исходной сетке, включая значения незаданных сторон.
    #[serde(default)]
    pub row_margins: BTreeMap<u32, CellMargins>,
    #[serde(default)]
    pub cell_margins: BTreeMap<u32, BTreeMap<u32, CellMargins>>,
}

/// Начало и длина области вдоль строк и столбцов.
#[derive(Clone, Copy)]
struct Span {
    start: u32,
    end: u32,
}

impl StyleParts {
    /// Строки или столбцы, которые занимает часть вокруг ячейки.
    fn reach(
        self,
        part: TablePart,
        table: &Table,
        bands: [u32; 2],
        at: (u32, u32),
    ) -> Option<[Span; 2]> {
        use TablePart::*;
        let (rows, columns) = (table.rows, table.columns);
        let all = |end| Span { start: 0, end };
        let first = Span { start: 0, end: 1 };
        let last = |end: u32| Span {
            start: end.saturating_sub(1),
            end,
        };
        let band = |is_odd: bool, at: u32, size: u32, inside: Span| {
            let step = at.checked_sub(inside.start).filter(|_| at < inside.end)?;
            let size = size.max(1);
            let number = step / size;
            let start = inside.start + number * size;
            (number.is_multiple_of(2) == is_odd).then_some(Span {
                start,
                end: (start + size).min(inside.end),
            })
        };
        let body = |has_first: bool, has_last: bool, count: u32| Span {
            start: u32::from(has_first),
            end: count.saturating_sub(u32::from(has_last)),
        };
        let row_body = body(self.first_row, self.last_row, rows);
        let column_body = body(self.first_column, self.last_column, columns);
        let area = match part {
            OddRows | EvenRows if self.row_bands => [
                band(part == OddRows, at.0, bands[0], row_body)?,
                all(columns),
            ],
            OddColumns | EvenColumns if self.column_bands => [
                all(rows),
                band(part == OddColumns, at.1, bands[1], column_body)?,
            ],
            FirstRow if self.first_row => [first, all(columns)],
            LastRow if self.last_row => [last(rows), all(columns)],
            FirstColumn if self.first_column => [all(rows), first],
            LastColumn if self.last_column => [all(rows), last(columns)],
            TopLeft if self.first_row && self.first_column => [first, first],
            TopRight if self.first_row && self.last_column => [first, last(columns)],
            BottomLeft if self.last_row && self.first_column => [last(rows), first],
            BottomRight if self.last_row && self.last_column => [last(rows), last(columns)],
            _ => return None,
        };
        let is_inside = |span: Span, at: u32| (span.start..span.end).contains(&at);
        (is_inside(area[0], at.0) && is_inside(area[1], at.1)).then_some(area)
    }
}

/// Какой стороне области соответствует сторона ячейки.
fn side(side: BorderSide, area: &CellArea, [rows, columns]: [Span; 2]) -> BorderSide {
    use BorderSide::*;
    let is_outer = match side {
        Top => area.row <= rows.start,
        Bottom => area.row + area.rows >= rows.end,
        Left => area.column <= columns.start,
        Right => area.column + area.columns >= columns.end,
        Horizontal | Vertical => true,
    };
    match side {
        Top | Bottom if !is_outer => Horizontal,
        Left | Right if !is_outer => Vertical,
        side => side,
    }
}

impl Table {
    /// Номер ряда в исходном файле, у нового — его образца.
    fn source_line(&self, axis: Axis, at: u32) -> u32 {
        let line = self.lines(axis).get(at as usize);
        line.and_then(|line| line.source()).unwrap_or(at)
    }

    /// Заливка и буквы, которые ячейка получает от стиля таблицы и сама.
    pub fn cell_look(&self, row: u32, column: u32) -> CellLook {
        let edges = &self.edges;
        let mut look = CellLook::default();
        if let Some(style) = &edges.style {
            look = style.look;
            for (part, own) in &style.looks {
                let place = (row, column);
                let reach = edges.parts.reach(*part, self, style.bands, place);
                if reach.is_some() {
                    look = own.over(look);
                }
            }
        }
        let own = edges.looks.get(&self.source_cell(row, column));
        look.fill = own.and_then(|(fill, _)| *fill).or(look.fill);
        look
    }

    pub fn cell_align(&self, row: u32, column: u32) -> CellAlign {
        if let Some(value) = self
            .edges
            .vertical
            .get(&row)
            .and_then(|line| line.get(&column))
        {
            return *value;
        }
        let own = self.edges.looks.get(&self.source_cell(row, column));
        own.map(|(_, align)| *align).unwrap_or_default()
    }

    /// Наименьшая высота строки в двадцатых долях пункта.
    pub fn row_height(&self, row: u32) -> u32 {
        let source = self.source_line(Axis::Rows, row);
        self.edges.heights.get(&source).copied().unwrap_or(0)
    }

    /// Поля остаются у своего образца при вставке соседних строк и столбцов.
    pub fn cell_margins(&self, row: u32, column: u32) -> CellMargins {
        let (row, column) = self.source_cell(row, column);
        self.edges
            .cell_margins
            .get(&row)
            .and_then(|line| line.get(&column))
            .or_else(|| self.edges.row_margins.get(&row))
            .copied()
            .unwrap_or(self.margins)
    }

    fn source_cell(&self, row: u32, column: u32) -> (u32, u32) {
        (
            self.source_line(Axis::Rows, row),
            self.source_line(Axis::Columns, column),
        )
    }

    /// Линии ячейки сверху, слева, снизу и справа.
    pub fn cell_edges(&self, area: &CellArea) -> [Option<BorderStyle>; 4] {
        use BorderSide::*;
        [Top, Left, Bottom, Right].map(|side| self.cell_edge(area, side))
    }

    fn cell_edge(&self, area: &CellArea, at: BorderSide) -> Option<BorderStyle> {
        let edges = &self.edges;
        // У объединённой ячейки нижнюю линию задаёт последнее продолжение.
        let row = match at {
            BorderSide::Bottom => area.row + area.rows.max(1) - 1,
            _ => area.row,
        };
        let source = self.source_line(Axis::Rows, row);
        let column = self.source_line(Axis::Columns, area.column);
        let whole = [
            Span {
                start: 0,
                end: self.rows,
            },
            Span {
                start: 0,
                end: self.columns,
            },
        ];
        let outer = side(at, area, whole);
        let own = edges.cells.get(&(source, column));
        let own = own.and_then(|own| own[at as usize].known());
        let from_part = || {
            let style = edges.style.as_ref()?;
            style.parts.iter().rev().find_map(|(part, own)| {
                let place = (row, area.column);
                let reach = edges.parts.reach(*part, self, style.bands, place)?;
                own[side(at, area, reach) as usize].known()
            })
        };
        let from_row = || edges.rows.get(&source)?[outer as usize].known();
        let direct = || match self.borders.side(outer) {
            Some(true) => Some(Some(self.border_styles[outer as usize])),
            Some(false) => Some(None),
            None => edges.own[outer as usize].known(),
        };
        let from_style = || edges.style.as_ref()?.edges[outer as usize].known();
        own.or_else(from_part)
            .or_else(from_row)
            .or_else(direct)
            .or_else(from_style)
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(eighths: u8) -> Edge {
        Edge::Line(BorderStyle {
            eighths,
            ..BorderStyle::default()
        })
    }

    fn widths(table: &Table, row: u32, column: u32) -> [u8; 4] {
        let edges = table.cell_edges(&table.area_at(row, column));
        edges.map(|edge| edge.map_or(0, |edge| edge.eighths))
    }

    #[test]
    fn style_parts_and_cells_override_the_table_lines() {
        let mut style = TableStyle {
            edges: [line(4); 6],
            ..TableStyle::default()
        };
        let mut heading = Edges::default();
        heading[BorderSide::Bottom as usize] = line(12);
        heading[BorderSide::Vertical as usize] = Edge::Hidden;
        style.parts.insert(TablePart::FirstRow, heading);
        let mut table = Table {
            rows: 3,
            columns: 2,
            ..Table::default()
        };
        assert_eq!(widths(&table, 0, 0), [0; 4]);
        table.edges.style = Some(Arc::new(style));
        assert_eq!(widths(&table, 0, 0), [4; 4]);
        table.edges.parts.first_row = true;
        assert_eq!(widths(&table, 0, 0), [4, 4, 12, 0]);
        assert_eq!(widths(&table, 1, 0), [4; 4]);
        let mut own = Edges::default();
        own[BorderSide::Bottom as usize] = Edge::Hidden;
        table.edges.cells.insert((0, 0), own);
        assert_eq!(widths(&table, 0, 0), [4, 4, 0, 0]);
    }

    #[test]
    fn cell_look_comes_from_the_style_part_and_the_cell() {
        let color = |value| Some(Fill::Color([value; 3]));
        let mut style = TableStyle::default();
        style.look.fill = color(1);
        let heading = CellLook {
            fill: color(2),
            bold: Some(true),
            color: Some([255; 3]),
            ..CellLook::default()
        };
        style.looks.insert(TablePart::FirstRow, heading);
        let mut table = Table {
            rows: 2,
            columns: 2,
            ..Table::default()
        };
        table.edges.style = Some(Arc::new(style));
        assert_eq!(table.cell_look(0, 0).fill, color(1));
        table.edges.parts.first_row = true;
        assert_eq!(table.cell_look(0, 0), heading);
        assert_eq!(table.cell_look(1, 0).fill, color(1));
        // Собственная заливка важнее, а буквы остаются от стиля.
        let own = (Some(Fill::None), CellAlign::Bottom);
        table.edges.looks.insert((0, 1), own);
        let look = table.cell_look(0, 1);
        assert_eq!((look.fill, look.bold), (Some(Fill::None), Some(true)));
        assert_eq!(table.cell_align(0, 1), CellAlign::Bottom);
    }

    #[test]
    fn bands_are_counted_after_the_first_row() {
        let mut odd = Edges::default();
        odd[BorderSide::Top as usize] = line(8);
        let mut style = TableStyle::default();
        style.parts.insert(TablePart::OddRows, odd);
        let mut table = Table {
            rows: 4,
            columns: 1,
            ..Table::default()
        };
        table.edges.style = Some(Arc::new(style));
        table.edges.parts = StyleParts {
            first_row: true,
            row_bands: true,
            ..StyleParts::default()
        };
        let tops = (0..4).map(|row| widths(&table, row, 0)[0]);
        assert_eq!(tops.collect::<Vec<_>>(), [0, 8, 0, 8]);
    }
}
