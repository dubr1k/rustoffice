//! Место на листе в пунктах: форматы задают его то ячейкой, то отступом от
//! края.

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS};
use ro_sheets::{ChartAnchor, Corner};

use crate::Sheet;

/// Размеры листа, где размер не задан, в пунктах.
const WIDTH: f64 = 48.0;
const HEIGHT: f64 = 15.0;

impl Sheet {
    /// Ширина столбца. Скрытый места не занимает.
    pub fn width(&self, column: u32) -> f64 {
        let own = self
            .columns
            .iter()
            .find(|own| (own.first..=own.last).contains(&column));
        match own {
            Some(own) if own.is_hidden => 0.0,
            Some(own) => own.width.or(self.default_width).unwrap_or(WIDTH),
            None => self.default_width.unwrap_or(WIDTH),
        }
    }

    /// Высота строки. Высоту по содержимому знает только программа, которая
    /// рисует лист, поэтому берётся обычная.
    pub fn height(&self, row: u32) -> f64 {
        match self.rows.get(&row) {
            Some(row) if row.is_hidden => 0.0,
            Some(row) => row.height.or(self.default_height).unwrap_or(HEIGHT),
            None => self.default_height.unwrap_or(HEIGHT),
        }
    }

    /// Отступ угла от начала листа.
    pub fn point(&self, corner: &Corner) -> (f64, f64) {
        let left: f64 = (0..corner.cell.column).map(|own| self.width(own)).sum();
        let usual = self.default_height.unwrap_or(HEIGHT);
        let known = self.rows.range(..corner.cell.row);
        // Обычных строк много, перебирать стоит только особые.
        let top = f64::from(corner.cell.row) * usual
            + known.map(|(row, _)| self.height(*row) - usual).sum::<f64>();
        (left + corner.x, top + corner.y)
    }

    /// Угол, который приходится на эту точку.
    pub fn corner(&self, x: f64, y: f64) -> Corner {
        let mut corner = Corner {
            x: x.max(0.0),
            y: y.max(0.0),
            ..Corner::default()
        };
        while corner.cell.column + 1 < MAX_COLUMNS {
            let width = self.width(corner.cell.column);
            if corner.x < width {
                break;
            }
            corner.x -= width;
            corner.cell.column += 1;
        }
        while corner.cell.row + 1 < MAX_ROWS {
            let height = self.height(corner.cell.row);
            if corner.y < height {
                break;
            }
            corner.y -= height;
            corner.cell.row += 1;
        }
        corner
    }

    /// Ширина и высота объекта.
    pub fn size(&self, anchor: &ChartAnchor) -> (f64, f64) {
        match anchor {
            ChartAnchor::Sized { width, height, .. } => (*width, *height),
            ChartAnchor::Cells { from, to } => {
                let (from, to) = (self.point(from), self.point(to));
                ((to.0 - from.0).max(1.0), (to.1 - from.1).max(1.0))
            }
        }
    }

    /// Оформление, которое ячейка получает от строки или столбца.
    pub fn look_at(&self, cell: Cell) -> usize {
        if let Some(own) = self.cells.get(&cell) {
            return own.look;
        }
        let row = self.rows.get(&cell.row).and_then(|row| row.look);
        row.unwrap_or_else(|| {
            let mut columns = self.columns.iter();
            let own = columns.find(|own| (own.first..=own.last).contains(&cell.column));
            own.map_or(0, |own| own.look)
        })
    }
}
