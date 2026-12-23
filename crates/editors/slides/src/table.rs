//! Таблица слайда и её стиль.

use ro_shapes::{Color, ColorChange, Fill, Line, Slot};

use crate::{Anchor, TextParagraph, TextStyle};

/// Поля ячейки по умолчанию.
pub const CELL_INSETS: [i64; 4] = [91_440, 45_720, 91_440, 45_720];

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Cell {
    /// Строка и столбец ячейки в файле.
    pub source: Option<(u32, u32)>,
    pub text: Vec<TextParagraph>,
    /// Сколько столбцов и строк занимает. У закрытой соседом слева первое число
    /// равно нулю, у закрытой сверху — второе.
    pub span: (u32, u32),
    /// Закрыта соседней объединённой ячейкой.
    pub is_covered: bool,
    /// Прямая заливка. `Some(Fill::None)` отменяет заливку стиля.
    pub fill: Option<Fill>,
    /// Прямые границы: слева, сверху, справа, снизу.
    pub borders: [Option<Line>; 4],
    pub anchor: Anchor,
    pub insets: [i64; 4],
}

impl Cell {
    pub fn new(text: &str) -> Self {
        Self {
            text: vec![TextParagraph::plain(text)],
            span: (1, 1),
            insets: CELL_INSETS,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub source: Option<u32>,
    pub height: i64,
    pub cells: Vec<Cell>,
}

/// Какие части таблицы стиль выделяет.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TableParts {
    pub first_row: bool,
    pub last_row: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub banded_rows: bool,
    pub banded_columns: bool,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub widths: Vec<i64>,
    pub rows: Vec<Row>,
    pub style: String,
    pub parts: TableParts,
}

impl Table {
    pub fn cell(&self, (row, column): (usize, usize)) -> Option<&Cell> {
        self.rows.get(row)?.cells.get(column)
    }

    /// Растягивает столбцы и строки на новый размер.
    pub fn stretch(&mut self, width: i64, height: i64) {
        self.stretch_columns(width);
        let heights = spread(self.rows.iter().map(|row| row.height).collect(), height);
        for (row, height) in self.rows.iter_mut().zip(heights) {
            row.height = height;
        }
    }

    /// Растягивает только столбцы: высота строк следует за текстом.
    pub fn stretch_columns(&mut self, width: i64) {
        self.widths = spread(std::mem::take(&mut self.widths), width);
    }

    /// Текст ячеек по строкам.
    pub fn plain(&self) -> Vec<Vec<String>> {
        let rows = self.rows.iter();
        rows.map(|row| {
            let cells = row.cells.iter();
            cells.map(|cell| crate::shape::lines(&cell.text)).collect()
        })
        .collect()
    }
}

/// Размеры с прежними пропорциями и новой суммой.
fn spread(sizes: Vec<i64>, whole: i64) -> Vec<i64> {
    let total: i64 = sizes.iter().sum::<i64>().max(1);
    let scale = whole as f64 / total as f64;
    let scaled = sizes.into_iter().map(|size| size as f64 * scale);
    scaled.map(|size| (size.round() as i64).max(1)).collect()
}

/// Границы части стиля: слева, сверху, справа, снизу, между строками, между
/// столбцами.
pub type Borders = [Option<Line>; 6];

/// Оформление одной части таблицы.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TablePart {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub color: Option<Color>,
    pub fill: Option<Fill>,
    pub borders: Borders,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableStyle {
    pub id: String,
    pub name: String,
    pub whole: TablePart,
    /// Нечётные и чётные полосы строк и столбцов.
    pub rows: [TablePart; 2],
    pub columns: [TablePart; 2],
    pub first_row: TablePart,
    pub last_row: TablePart,
    pub first_column: TablePart,
    pub last_column: TablePart,
}

/// Готовый вид ячейки.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CellLook {
    pub fill: Fill,
    /// Слева, сверху, справа, снизу.
    pub borders: [Option<Line>; 4],
    pub style: TextStyle,
}

impl Table {
    /// Вид ячейки: стиль таблицы, поверх него выделенные части, поверх них —
    /// прямое оформление.
    pub fn look(&self, style: Option<&TableStyle>, row: usize, column: usize) -> CellLook {
        let (rows, columns) = (self.rows.len(), self.widths.len());
        let mut output = CellLook::default();
        let parts = &self.parts;
        let is_first_row = parts.first_row && row == 0;
        let is_last_row = parts.last_row && row + 1 == rows;
        let is_first_column = parts.first_column && column == 0;
        let is_last_column = parts.last_column && column + 1 == columns;
        if let Some(style) = style {
            let mut add = |part: &TablePart, top: bool, bottom: bool, left: bool, right: bool| {
                let edge = |outer: usize, inner: usize, is_edge: bool| {
                    part.borders[if is_edge { outer } else { inner }].clone()
                };
                let own = [
                    edge(0, 5, left),
                    edge(1, 4, top),
                    edge(2, 5, right),
                    edge(3, 4, bottom),
                ];
                for (slot, own) in output.borders.iter_mut().zip(own) {
                    *slot = own.or(slot.take());
                }
                if let Some(fill) = &part.fill {
                    output.fill = fill.clone();
                }
                output.style = TextStyle {
                    bold: part.bold,
                    italic: part.italic,
                    color: part.color.clone(),
                    ..TextStyle::default()
                }
                .over(&output.style);
            };
            let (top, bottom) = (row == 0, row + 1 == rows);
            let (left, right) = (column == 0, column + 1 == columns);
            add(&style.whole, top, bottom, left, right);
            let start = usize::from(parts.first_column);
            if parts.banded_columns && !is_first_column && !is_last_column {
                let band = &style.columns[(column - start.min(column)) % 2];
                add(band, top, bottom, true, true);
            }
            let start = usize::from(parts.first_row);
            if parts.banded_rows && !is_first_row && !is_last_row {
                let band = &style.rows[(row - start.min(row)) % 2];
                add(band, true, true, left, right);
            }
            if is_first_column {
                add(&style.first_column, top, bottom, true, true);
            }
            if is_last_column {
                add(&style.last_column, top, bottom, true, true);
            }
            if is_last_row {
                add(&style.last_row, true, true, left, right);
            }
            if is_first_row {
                add(&style.first_row, true, true, left, right);
            }
        }
        if let Some(cell) = self.cell((row, column)) {
            if let Some(fill) = &cell.fill {
                output.fill = fill.clone();
            }
            for (slot, own) in output.borders.iter_mut().zip(&cell.borders) {
                if own.is_some() {
                    slot.clone_from(own);
                }
            }
        }
        output
    }
}

impl TableStyle {
    /// Стили, которые PowerPoint знает без описания в файле: сетка, без
    /// оформления и средний стиль 2 в цветах темы.
    pub fn built_in() -> Vec<Self> {
        let medium = |id: &str, name: &str, slot: Slot| {
            let light = Color::theme(Slot::Light1);
            let edge = |width: i64| Some(Line::solid(light.clone(), width));
            let tint = |amount| {
                let color = Color::theme(slot).with(ColorChange::Tint, amount);
                Some(Fill::Solid(color))
            };
            let strong = |borders: Borders| TablePart {
                bold: Some(true),
                color: Some(light.clone()),
                fill: Some(Fill::Solid(Color::theme(slot))),
                borders,
                ..TablePart::default()
            };
            let band = TablePart {
                fill: tint(40_000),
                ..TablePart::default()
            };
            let none = || [None, None, None, None, None, None];
            Self {
                id: id.to_owned(),
                name: name.to_owned(),
                whole: TablePart {
                    color: Some(Color::theme(Slot::Dark1)),
                    fill: tint(20_000),
                    borders: std::array::from_fn(|_| edge(12_700)),
                    ..TablePart::default()
                },
                rows: [band.clone(), TablePart::default()],
                columns: [band, TablePart::default()],
                first_row: strong([None, None, None, edge(38_100), None, None]),
                last_row: strong([None, edge(38_100), None, None, None, None]),
                first_column: strong(none()),
                last_column: strong(none()),
            }
        };
        let grid = Self {
            id: "{5940675A-B579-460E-94D1-54222C63F5DA}".to_owned(),
            name: "No Style, Table Grid".to_owned(),
            whole: TablePart {
                color: Some(Color::theme(Slot::Text1)),
                fill: Some(Fill::None),
                borders: std::array::from_fn(|_| {
                    Some(Line::solid(Color::theme(Slot::Text1), 12_700))
                }),
                ..TablePart::default()
            },
            ..Self::default()
        };
        let plain = Self {
            id: "{2D5ABB26-0587-4C30-8999-92F81FD0307C}".to_owned(),
            name: "No Style, No Grid".to_owned(),
            whole: TablePart {
                color: Some(Color::theme(Slot::Text1)),
                fill: Some(Fill::None),
                ..TablePart::default()
            },
            ..Self::default()
        };
        vec![
            medium(Self::STANDARD, "Medium Style 2 - Accent 1", Slot::Accent1),
            medium(
                "{21E4AEA4-8DFA-4A89-87EB-49C32662AFE0}",
                "Medium Style 2 - Accent 2",
                Slot::Accent2,
            ),
            medium(
                "{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}",
                "Medium Style 2 - Accent 3",
                Slot::Accent3,
            ),
            medium(
                "{00A15C55-8517-42AA-B614-E9B94910E393}",
                "Medium Style 2 - Accent 4",
                Slot::Accent4,
            ),
            medium(
                "{7DF18680-E054-41AD-8BC1-D1AEF772440D}",
                "Medium Style 2 - Accent 5",
                Slot::Accent5,
            ),
            medium(
                "{93296810-A885-4BE3-A3E7-6D5BEEA58F35}",
                "Medium Style 2 - Accent 6",
                Slot::Accent6,
            ),
            medium(
                "{073A0DAA-6AF3-43AB-8588-CEC1D06C72B9}",
                "Medium Style 2",
                Slot::Dark1,
            ),
            grid,
            plain,
        ]
    }

    /// Стиль новой таблицы.
    pub const STANDARD: &'static str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";
}
