//! Условное форматирование видимых ячеек. Каждая считается один раз после
//! правки книги: проверка формул при каждой перерисовке заметно тормозила бы.

use std::borrow::Cow;
use std::collections::HashMap;

use egui::{Color32, Mesh, Painter, Rect, Stroke, pos2, vec2};
use ro_calc::{Cell, CellKey, SheetId};
use ro_sheets::{BarLook, CellFormat, Highlights, Look, Workbook};
use ro_view_kit::rgb;

/// Больше ячеек в памяти не держим: прокрутка большого листа их меняет.
const MAX_KNOWN: usize = 100_000;

#[derive(Default)]
pub(crate) struct Highlighter {
    rules: Option<Highlights>,
    looks: HashMap<Cell, Look>,
}

impl Highlighter {
    /// Готовит правила листа заново: книга изменилась или показан другой лист.
    pub fn reset(&mut self, book: &Workbook, sheet: SheetId) {
        self.looks.clear();
        self.rules = match book.rules(sheet).is_empty() {
            true => None,
            false => Some(Highlights::new(book, sheet)).filter(|rules| !rules.is_empty()),
        };
    }

    /// Считает вид ячеек, которых ещё не спрашивали.
    pub fn prepare(&mut self, book: &Workbook, cells: impl Iterator<Item = Cell>) {
        let Some(rules) = &self.rules else { return };
        if self.looks.len() > MAX_KNOWN {
            self.looks.clear();
        }
        let is_new = |cell: &Cell| !self.looks.contains_key(cell) && rules.covers(*cell);
        let cells: Vec<Cell> = cells.filter(is_new).collect();
        if cells.is_empty() {
            return;
        }
        let looks = rules.looks(book, &cells);
        self.looks.extend(cells.into_iter().zip(looks));
    }

    pub fn is_active(&self) -> bool {
        self.rules.is_some()
    }

    pub fn look(&self, cell: Cell) -> Option<&Look> {
        self.looks.get(&cell).filter(|look| !look.is_plain())
    }

    /// Формат ячейки вместе со стилем таблицы и условным.
    pub fn format<'a>(&self, book: &'a Workbook, key: CellKey) -> Cow<'a, CellFormat> {
        let format = book.styled_format(key);
        match self.look(key.cell) {
            Some(look) => Cow::Owned(look.apply(&format).into_owned()),
            None => format,
        }
    }
}

/// Полоса гистограммы внутри ячейки.
pub(crate) fn paint_bar(painter: &Painter, cell: Rect, bar: &BarLook, surface: Color32) {
    let area = cell.shrink2(vec2(2.0, 2.0));
    if area.width() <= 0.0 || area.height() <= 0.0 {
        return;
    }
    let x = |share: f64| area.left() + area.width() * share as f32;
    let rect = Rect::from_x_y_ranges(x(bar.from)..=x(bar.to), area.y_range());
    let color = rgb(bar.color);
    if rect.width() > 0.0 {
        if bar.is_solid {
            painter.rect_filled(rect, 0.0, color);
        } else {
            // Цвет слабеет от оси к концу полосы.
            let pale = color.lerp_to_gamma(surface, 0.75);
            let is_left = bar.axis.is_some_and(|axis| bar.from < axis);
            let (left, right) = if is_left {
                (pale, color)
            } else {
                (color, pale)
            };
            let mut mesh = Mesh::default();
            mesh.colored_vertex(rect.left_top(), left);
            mesh.colored_vertex(rect.right_top(), right);
            mesh.colored_vertex(rect.right_bottom(), right);
            mesh.colored_vertex(rect.left_bottom(), left);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(mesh);
        }
    }
    if let Some(axis) = bar.axis {
        let line = Stroke::new(1.0, Color32::GRAY);
        let dashes = egui::Shape::dashed_line(
            &[pos2(x(axis), cell.top()), pos2(x(axis), cell.bottom())],
            line,
            2.0,
            2.0,
        );
        painter.extend(dashes);
    }
}
