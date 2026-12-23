//! Таблица слайда: размеры строк по тексту, заливка и границы ячеек.

use egui::{Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use ro_slides::shapes::{Fill, Line};
use ro_slides::{CellLook, EMU_PER_POINT, LevelStyle, Presentation, Shape, Slide, Table};
use ro_view_kit::rgb;

use crate::body::{Body, Shaper, Text};

/// Таблица, готовая к рисованию. Координаты — от её левого верхнего угла.
pub(crate) struct Grid {
    pub columns: Vec<f32>,
    pub rows: Vec<f32>,
    looks: Vec<Vec<CellLook>>,
    levels: Vec<LevelStyle>,
}

impl Grid {
    /// Строка не ниже своего текста: PowerPoint растягивает её так же.
    pub fn new(
        shaper: &mut Shaper<'_>,
        deck: &Presentation,
        slide: &Slide,
        table: &Table,
        width: f32,
    ) -> Self {
        let mut styles = deck.table_styles.iter();
        let style = styles.find(|style| style.id == table.style);
        let levels = deck.master(slide).map(|master| master.other.as_slice());
        let levels = ro_slides::resolve_levels(levels.unwrap_or_default());
        let total: i64 = table.widths.iter().sum::<i64>().max(1);
        let mut columns = vec![0.0];
        let mut at = 0.0;
        for own in &table.widths {
            at += *own as f32 / total as f32 * width;
            columns.push(at);
        }
        let count = table.widths.len();
        let looks: Vec<Vec<CellLook>> = (0..table.rows.len())
            .map(|row| {
                (0..count)
                    .map(|column| table.look(style, row, column))
                    .collect()
            })
            .collect();
        let emu = |value: i64| (value as f64 / EMU_PER_POINT as f64) as f32 * shaper.scale;
        let mut heights: Vec<f32> = table.rows.iter().map(|row| emu(row.height)).collect();
        for (row, line) in table.rows.iter().enumerate() {
            for (column, cell) in line.cells.iter().enumerate().take(count) {
                if cell.is_covered || cell.span.1 > 1 {
                    continue;
                }
                let end = (column + cell.span.0.max(1) as usize).min(count);
                let room = columns[end] - columns[column];
                let text = Text::cell(cell, &levels, &looks[row][column].style);
                let needed = shaper.body(&text, vec2(room, 0.0)).height;
                heights[row] = heights[row].max(needed);
            }
        }
        let mut rows = vec![0.0];
        let mut at = 0.0;
        for height in heights {
            at += height;
            rows.push(at);
        }
        Self {
            columns,
            rows,
            looks,
            levels,
        }
    }

    /// Место ячейки вместе с объединёнными соседями.
    pub fn cell(&self, table: &Table, (row, column): (usize, usize)) -> Option<Rect> {
        let cell = table.cell((row, column))?;
        let end = |from: usize, span: u32, count: usize| (from + span.max(1) as usize).min(count);
        let right = end(column, cell.span.0, self.columns.len() - 1);
        let bottom = end(row, cell.span.1, self.rows.len() - 1);
        Some(Rect::from_min_max(
            pos2(*self.columns.get(column)?, *self.rows.get(row)?),
            pos2(self.columns[right], self.rows[bottom]),
        ))
    }

    /// Ячейка под точкой. Объединённую находит и по закрытой части.
    pub fn hit(&self, table: &Table, point: Vec2) -> Option<(usize, usize)> {
        let find = |edges: &[f32], at: f32| {
            let last = edges.len().checked_sub(2)?;
            let found = edges[1..].iter().position(|edge| at < *edge);
            Some(found.unwrap_or(last))
        };
        let row = find(&self.rows, point.y)?;
        let column = find(&self.columns, point.x)?;
        if !table.cell((row, column))?.is_covered {
            return Some((row, column));
        }
        let at = pos2(point.x, point.y);
        let all = (0..=row).flat_map(|row| (0..=column).map(move |column| (row, column)));
        let mut open = all.filter(|cell| table.cell(*cell).is_some_and(|cell| !cell.is_covered));
        open.find(|cell| {
            self.cell(table, *cell)
                .is_some_and(|rect| rect.contains(at))
        })
    }

    /// Текст ячейки и её место.
    pub fn body(
        &self,
        shaper: &mut Shaper<'_>,
        table: &Table,
        at: (usize, usize),
    ) -> Option<(Rect, Body)> {
        let rect = self.cell(table, at)?;
        let look = self.looks.get(at.0)?.get(at.1)?;
        let text = Text::cell(table.cell(at)?, &self.levels, &look.style);
        Some((rect, shaper.body(&text, rect.size())))
    }

    pub fn paint(&self, painter: &Painter, shaper: &mut Shaper<'_>, shape: &Shape, corner: Pos2) {
        let Some(table) = &shape.table else {
            return;
        };
        let open = |row: usize, column: usize| {
            let cell = table.cell((row, column))?;
            (!cell.is_covered).then_some((row, column))
        };
        let all: Vec<(usize, usize)> = (0..table.rows.len())
            .flat_map(|row| (0..table.widths.len()).filter_map(move |column| open(row, column)))
            .collect();
        for at in &all {
            let Some(rect) = self.cell(table, *at) else {
                continue;
            };
            let look = &self.looks[at.0][at.1];
            let color = match &look.fill {
                Fill::None | Fill::Picture { .. } => continue,
                fill => fill.color().map(|color| color.resolve(shaper.theme)),
            };
            if let Some([r, g, b, a]) = color {
                let color = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
                painter.rect_filled(rect.translate(corner.to_vec2()), 0.0, color);
            }
        }
        for at in &all {
            let Some(rect) = self.cell(table, *at) else {
                continue;
            };
            let rect = rect.translate(corner.to_vec2());
            let sides = [
                [rect.left_top(), rect.left_bottom()],
                [rect.left_top(), rect.right_top()],
                [rect.right_top(), rect.right_bottom()],
                [rect.left_bottom(), rect.right_bottom()],
            ];
            for (line, ends) in self.looks[at.0][at.1].borders.iter().zip(sides) {
                if let Some(stroke) = line.as_ref().and_then(|line| stroke(line, shaper)) {
                    painter.line_segment(ends, stroke);
                }
            }
        }
        for at in &all {
            if let Some((rect, body)) = self.body(shaper, table, *at) {
                let place = corner + rect.min.to_vec2();
                for line in &body.lines {
                    painter.galley(
                        place + line.corner,
                        line.galley.clone(),
                        egui::Color32::BLACK,
                    );
                    if let Some((label, shift)) = &line.label {
                        painter.galley(place + *shift, label.clone(), egui::Color32::BLACK);
                    }
                }
            }
        }
    }
}

fn stroke(line: &Line, shaper: &Shaper<'_>) -> Option<Stroke> {
    let color = line.fill.color()?.opaque(shaper.theme);
    let width = (line.width as f64 / EMU_PER_POINT as f64) as f32 * shaper.scale;
    Some(Stroke::new(width.max(0.5), rgb(color)))
}
