//! Сборка таблиц из строк, описанных правыми краями ячеек, как в RTF и DOC.
//! Общая сетка строится в конце.

use crate::{Align, Block, Cell, Edge, Merge, Row, Table, VerticalAlign};

/// Описание ячейки: где она кончается и как выглядит.
#[derive(Debug, Clone, Default)]
pub struct CellPlan {
    pub right: i32,
    /// Продолжение ячейки слева.
    pub is_joined: bool,
    pub merge: Merge,
    pub edges: [Option<Edge>; 4],
    pub fill: Option<[u8; 3]>,
    pub align: VerticalAlign,
}

/// Описание строки.
#[derive(Debug, Clone, Default)]
pub struct RowPlan {
    pub left: i32,
    pub cells: Vec<CellPlan>,
    /// Ячейка, у которой ещё нет правого края.
    pub cell: CellPlan,
    /// Линии таблицы: сверху, справа, снизу, слева, между строками и между
    /// столбцами.
    pub edges: [Option<Edge>; 6],
    /// Отрицательная высота — точная.
    pub height: i32,
    pub is_heading: bool,
    pub align: Option<Align>,
    /// Поля ячеек слева и справа, если своих нет.
    pub gap: i32,
    pub margins: [Option<i32>; 4],
}

/// Таблица, строки которой ещё читаются.
#[derive(Debug, Default)]
pub struct Grid {
    /// Содержимое ячейки, которая сейчас читается.
    pub current: Vec<Block>,
    cells: Vec<Vec<Block>>,
    rows: Vec<(RowPlan, Vec<Vec<Block>>)>,
}

impl Grid {
    pub fn end_cell(&mut self) {
        self.cells.push(std::mem::take(&mut self.current));
    }

    pub fn end_row(&mut self, plan: RowPlan) {
        if !self.current.is_empty() {
            self.end_cell();
        }
        let cells = std::mem::take(&mut self.cells);
        if !cells.is_empty() {
            self.rows.push((plan, cells));
        }
    }

    pub fn finish(mut self) -> Option<Table> {
        if !self.current.is_empty() || !self.cells.is_empty() {
            let plan = self.rows.last().map(|(plan, _)| plan.clone());
            self.end_row(plan.unwrap_or_default());
        }
        for (plan, cells) in &mut self.rows {
            plan.complete(cells.len());
        }
        let first = &self.rows.first()?.0;
        let (align, gap, margins) = (first.align, first.gap, first.margins);
        let sides = self.rows.iter().flat_map(|(plan, _)| {
            let own = plan.cells.iter().map(|cell| cell.right);
            own.chain([plan.left])
        });
        let grid = Table::grid(sides);
        let last = self.rows.len() - 1;
        let rows = self.rows.into_iter().enumerate();
        let rows =
            rows.map(|(index, (plan, cells))| plan.row(cells, &grid, index == 0, index == last));
        let margin = |side: usize, default: i32| margins[side].unwrap_or(default);
        Some(Table {
            widths: grid.windows(2).map(|pair| pair[1] - pair[0]).collect(),
            rows: rows.collect(),
            align,
            indent: grid.first().copied().unwrap_or_default(),
            margins: Some([margin(0, 0), margin(1, gap), margin(2, 0), margin(3, gap)]),
        })
    }
}

impl RowPlan {
    /// Добавляет края ячейкам, которых нет в описании.
    fn complete(&mut self, count: usize) {
        while self.cells.len() < count {
            let right = self.cells.last().map_or(self.left, |cell| cell.right);
            self.cells.push(CellPlan {
                right: right.saturating_add(1440),
                ..CellPlan::default()
            });
        }
    }

    fn row(self, contents: Vec<Vec<Block>>, grid: &[i32], is_first: bool, is_last: bool) -> Row {
        let mut row = Row {
            height: (self.height != 0).then_some((self.height.saturating_abs(), self.height < 0)),
            is_heading: self.is_heading,
            ..Row::default()
        };
        let mut start = Table::nearest(grid, self.left);
        if start > 0 {
            row.cells.push(Cell {
                columns: start,
                ..Cell::default()
            });
        }
        let count = self.cells.len();
        let [top, right, bottom, left, inner, between] = self.edges;
        for (index, (plan, blocks)) in self.cells.into_iter().zip(contents).enumerate() {
            let end = Table::nearest(grid, plan.right);
            let columns = end.saturating_sub(start);
            start = end.max(start);
            // Объединённые по ширине ячейки читаются одной широкой.
            if let Some(last) = row.cells.last_mut().filter(|_| plan.is_joined) {
                last.columns += columns;
                last.edges[1] = plan.edges[1];
                continue;
            }
            let base = [
                if is_first { top } else { inner },
                if index + 1 == count { right } else { between },
                if is_last { bottom } else { inner },
                if index == 0 { left } else { between },
            ];
            row.cells.push(Cell {
                columns: columns.max(1),
                merge: plan.merge,
                edges: std::array::from_fn(|side| plan.edges[side].or(base[side])),
                fill: plan.fill,
                align: plan.align,
                blocks: if plan.merge == Merge::Below {
                    Vec::new()
                } else {
                    blocks
                },
            });
        }
        row
    }
}
