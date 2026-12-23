//! Линии таблицы: от стиля таблицы и проведённые поверх.

use std::collections::HashMap;

use ro_shapes::Dash;

use super::{Area, Table};
use crate::file::{File, Message};
use crate::ids;
use crate::paint::{self, Ink};
use crate::style::Style;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// Толщина в пунктах.
    pub width: f64,
    pub color: [u8; 3],
    pub dash: Dash,
}

/// Направление линии сетки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Way {
    /// Над строкой.
    Across,
    /// Слева от столбца.
    Down,
}

/// Отрезки сетки: линия, её номер и номер ячейки вдоль неё. Соседние ячейки
/// делят одну линию, поэтому хранится она один раз.
#[derive(Debug, Default)]
pub struct Edges(HashMap<(Way, u32, u32), Stroke>);

/// Дальше линии рисовались бы на пустом месте.
const MAX_SEGMENTS: usize = 4_000_000;

fn stroke(own: Message) -> Option<Stroke> {
    if !paint::is_drawn(own) {
        return None;
    }
    let ink = own.message(1).and_then(Ink::read)?;
    (!ink.is_clear()).then(|| Stroke {
        width: own.float(2).unwrap_or(1.0).clamp(0.0, 100.0),
        color: ink.flat(),
        dash: paint::dash(own),
    })
}

/// Линии одной части таблицы: край, черта у данных и внутренние.
struct Zone {
    rows: (u32, u32),
    columns: (u32, u32),
    horizontal: Option<Stroke>,
    vertical: Option<Stroke>,
}

impl Edges {
    pub fn read(file: &File, table: &Table, style: &Style, layers: Option<u64>) -> Self {
        let mut edges = Self::default();
        let cells = (table.rows as usize).saturating_mul(table.columns as usize);
        if cells <= MAX_SEGMENTS {
            edges.plain(table, style);
        }
        if let Some(own) = file.get(layers, &[ids::STROKES]) {
            edges.drawn(file, table, own);
        }
        edges
    }

    fn set(&mut self, way: Way, line: u32, at: u32, own: Option<Stroke>) {
        match own {
            Some(own) => self.0.insert((way, line, at), own),
            None => self.0.remove(&(way, line, at)),
        };
    }

    /// Линии стиля таблицы.
    fn plain(&mut self, table: &Table, style: &Style) {
        const PROPERTIES: u64 = 11;
        let find = |field: u64| style.find(PROPERTIES, |own| own.message(field));
        let line = |field: u64| find(field).and_then(stroke);
        let shown = |field: u64, usual: bool| {
            let own = style.find(PROPERTIES, |own| own.flag(field));
            own.unwrap_or(usual)
        };
        let (rows, columns) = (table.rows, table.columns);
        let head = table.header_rows.min(rows);
        let foot = rows.saturating_sub(table.footer_rows).max(head);
        let side = table.header_columns.min(columns);
        let is_across = shown(34, true);
        let is_down = shown(33, true);
        // Включатели сетки относятся к данным, у заголовков линии свои.
        let zones = [
            Zone {
                rows: (head, foot),
                columns: (side, columns),
                horizontal: line(60).filter(|_| is_across),
                vertical: line(61).filter(|_| is_down),
            },
            Zone {
                rows: (head, foot),
                columns: (0, side),
                horizontal: line(52).filter(|_| is_across),
                vertical: line(53).filter(|_| is_down),
            },
            Zone {
                rows: (0, head),
                columns: (0, columns),
                horizontal: line(48).filter(|_| is_across),
                vertical: line(49).filter(|_| is_down),
            },
            Zone {
                rows: (foot, rows),
                columns: (0, columns),
                horizontal: line(56).filter(|_| is_across),
                vertical: line(57).filter(|_| is_down),
            },
        ];
        for zone in zones {
            for row in zone.rows.0..zone.rows.1 {
                for column in zone.columns.0..zone.columns.1 {
                    if row > zone.rows.0 {
                        self.set(Way::Across, row, column, zone.horizontal);
                    }
                    if column > zone.columns.0 {
                        self.set(Way::Down, column, row, zone.vertical);
                    }
                }
            }
        }
        if shown(38, true) {
            let across = line(58);
            let down = line(59);
            for column in 0..columns {
                self.set(Way::Across, 0, column, line(47).or(across));
                self.set(Way::Across, rows, column, line(55).or(across));
            }
            for row in 0..rows {
                self.set(Way::Down, 0, row, line(50).or(down));
                self.set(Way::Down, columns, row, down);
            }
        }
        if side > 0 && side < columns && shown(36, true) {
            let own = line(51);
            (head..foot).for_each(|row| self.set(Way::Down, side, row, own));
        }
        for (at, field, is_shown) in [(head, 46, shown(35, true)), (foot, 54, shown(37, true))] {
            if at > 0 && at < rows && is_shown {
                let own = line(field);
                (0..columns).for_each(|column| self.set(Way::Across, at, column, own));
            }
        }
    }

    /// Линии, которые человек провёл сам. Поздние ложатся поверх ранних.
    fn drawn(&mut self, file: &File, table: &Table, own: Message) {
        let mut runs = Vec::new();
        for (field, way, shift) in [
            (4, Way::Down, 0),
            (5, Way::Down, 1),
            (6, Way::Across, 0),
            (7, Way::Across, 1),
        ] {
            for id in own.references(field) {
                let Some(layer) = file.get(Some(id), &[ids::STROKE_LAYER]) else {
                    continue;
                };
                let line = layer.number(1).unwrap_or(0) as u32;
                let line = line.saturating_add(shift);
                for run in layer.messages(2) {
                    runs.push((run.number(4).unwrap_or(0), way, line, run));
                }
            }
        }
        runs.sort_by_key(|own| own.0);
        for (_, way, line, run) in runs {
            let count = match way {
                Way::Across => table.columns,
                Way::Down => table.rows,
            };
            let start = run.int(1).unwrap_or(0).clamp(0, i64::from(count)) as u32;
            let length = run.number(2).unwrap_or(0).min(u64::from(count)) as u32;
            let own = run.message(3).and_then(stroke);
            for at in start..start.saturating_add(length).min(count) {
                self.set(way, line, at, own);
            }
        }
    }

    /// Линии вокруг области: слева, сверху, справа, снизу.
    pub fn around(&self, area: Area) -> [Option<Stroke>; 4] {
        let get = |way: Way, line: u32, at: u32| self.0.get(&(way, line, at)).copied();
        [
            get(Way::Down, area.columns.0, area.rows.0),
            get(Way::Across, area.rows.0, area.columns.0),
            get(Way::Down, area.columns.1 + 1, area.rows.0),
            get(Way::Across, area.rows.1 + 1, area.columns.0),
        ]
    }
}
