//! Таблицы.

use crate::{Align, Block, Edge};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// Объединение ячеек по вертикали.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Merge {
    #[default]
    None,
    Start,
    /// Продолжение ячейки сверху. Своего содержимого у неё нет.
    Below,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    /// Сколько столбцов сетки занимает ячейка.
    pub columns: usize,
    pub merge: Merge,
    /// Линии: сверху, справа, снизу, слева.
    pub edges: [Option<Edge>; 4],
    /// Явные поля ячейки поверх полей таблицы. Нулевое поле отменяет отступ.
    pub margins: [Option<i32>; 4],
    pub fill: Option<[u8; 3]>,
    pub align: VerticalAlign,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Высота и признак точной высоты.
    pub height: Option<(i32, bool)>,
    /// Строка повторяется на каждой странице.
    pub is_heading: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    /// Ширина столбцов сетки.
    pub widths: Vec<i32>,
    pub rows: Vec<Row>,
    pub align: Option<Align>,
    pub indent: i32,
    /// Поля внутри ячеек: сверху, справа, снизу, слева.
    pub margins: Option<[i32; 4]>,
}

impl Table {
    /// Поля ячейки в двадцатых долях пункта, начиная с верхнего по часовой стрелке.
    pub fn cell_margins(&self, cell: &Cell) -> [i32; 4] {
        let defaults = self.margins.unwrap_or([0, 108, 0, 108]);
        std::array::from_fn(|side| cell.margins[side].unwrap_or(defaults[side]))
    }

    /// Строит общую сетку по правым краям ячеек каждой строки и сообщает, где
    /// в ней проходят границы. Так описывают строки RTF и DOC.
    pub fn grid(edges: impl IntoIterator<Item = i32>) -> Vec<i32> {
        /// Разница в пару двадцатых долей — ошибка округления.
        const CLOSE: i32 = 10;
        let mut edges: Vec<i32> = edges.into_iter().collect();
        edges.sort_unstable();
        edges.dedup_by(|next, last| *next - *last < CLOSE);
        edges
    }

    /// Сколько строк ниже этой продолжают ячейку в столбце сетки.
    pub fn below(&self, row: usize, column: usize) -> usize {
        let rows = self.rows.iter().skip(row + 1);
        let continues = rows.take_while(|row| {
            let mut place = 0;
            row.cells.iter().any(|cell| {
                let is_here = place == column && cell.merge == Merge::Below;
                place += cell.columns.max(1);
                is_here
            })
        });
        continues.count()
    }

    /// Номер границы сетки, ближайшей к этому месту.
    pub fn nearest(grid: &[i32], place: i32) -> usize {
        let known = grid.iter().enumerate();
        let nearest = known.min_by_key(|(_, edge)| (**edge - place).abs());
        nearest.map_or(0, |(index, _)| index)
    }
}
