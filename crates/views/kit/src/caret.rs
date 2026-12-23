//! Каретка и выделение внутри готовой вёрстки абзаца. Позиция — номер символа,
//! координаты отсчитываются от левого верхнего угла вёрстки.

use std::ops::Range;

use egui::text::{CCursor, CharIndex};
use egui::{Color32, FontId, Galley, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};

fn cursor(index: usize) -> CCursor {
    CCursor::new(CharIndex(index))
}

/// Прямоугольник каретки нулевой ширины.
pub fn caret(galley: &Galley, index: usize) -> Rect {
    galley.pos_from_cursor(cursor(index))
}

/// Символ под указателем. За краем строки — её начало или конец.
pub fn hit(galley: &Galley, position: Vec2) -> usize {
    galley.cursor_from_pos(position).index.0
}

/// Номер строки, в которой стоит каретка.
pub fn row_of(galley: &Galley, index: usize) -> usize {
    galley.layout_from_cursor(cursor(index)).row
}

/// Строка символа и место, которое он занимает. Каретка перед символом для
/// этого не годится: на месте переноса она остаётся в предыдущей строке.
pub fn symbol(galley: &Galley, index: usize) -> Option<(usize, Rect)> {
    let mut start = 0;
    for (number, row) in galley.rows.iter().enumerate() {
        let found = index.checked_sub(start).and_then(|at| row.glyphs.get(at));
        if let Some(glyph) = found {
            let left = row.pos.x + glyph.pos.x;
            let right = left + glyph.advance_width;
            let rect = row.rect();
            let place = Rect::from_x_y_ranges(left..=right, rect.y_range());
            return Some((number, place));
        }
        start += row.char_count_including_newline().0;
    }
    None
}

/// Соседняя строка на той же горизонтали. `None` — строк в эту сторону больше нет.
pub fn vertical(galley: &Galley, index: usize, x: f32, down: bool) -> Option<usize> {
    let row = row_of(galley, index);
    let next = match down {
        true => row + 1,
        false => row.checked_sub(1)?,
    };
    let rect = galley.rows.get(next)?.rect();
    Some(hit(galley, vec2(x, rect.center().y)))
}

/// Начало или конец строки на экране.
pub fn row_edge(galley: &Galley, index: usize, end: bool) -> usize {
    let cursor = cursor(index);
    let edge = match end {
        true => galley.cursor_end_of_row(&cursor),
        false => galley.cursor_begin_of_row(&cursor),
    };
    edge.index.0
}

/// Видна ли мигающая каретка в этом кадре. Когда система просит меньше
/// движения, она не мигает.
pub fn is_lit(ui: &Ui) -> bool {
    if !ui.style().visuals.text_cursor.blink {
        return true;
    }
    let part = ui.input(|input| input.time).fract();
    let next = if part < 0.6 { 0.6 } else { 1.0 };
    ui.ctx()
        .request_repaint_after_secs((next - part) as f32 + 0.01);
    part < 0.6
}

/// Незавершённая композиция символов поверх текста у каретки.
pub fn composition(ui: &Ui, at: Pos2, height: f32, text: &str, ink: Color32, paper: Color32) {
    let painter = ui.painter();
    let font = FontId::proportional(height * 0.8);
    let galley = painter.layout_no_wrap(text.to_owned(), font, ink);
    let area = Rect::from_min_size(at, galley.size());
    painter.rect_filled(area.expand(1.0), 2.0, paper);
    painter.galley(at, galley, ink);
    painter.hline(area.x_range(), area.bottom(), Stroke::new(1.0, ink));
}

/// Прямоугольники выделения по строкам. `to_end` — выделение продолжается в
/// следующем абзаце, конец строки тоже отмечается.
pub fn selection(galley: &Galley, range: Range<usize>, to_end: bool) -> Vec<Rect> {
    let mut output = Vec::new();
    let mut start = 0;
    let last = galley.rows.len().saturating_sub(1);
    for (index, row) in galley.rows.iter().enumerate() {
        let count = row.char_count_excluding_newline().0;
        let end = start + count;
        let is_inside = range.start <= end && range.end >= start;
        if is_inside && (range.start < range.end || to_end) {
            let rect = row.rect();
            let from = range.start.max(start) - start;
            let to = range.end.min(end) - start;
            let left = row.pos.x + row.x_offset(CharIndex(from));
            let mut right = row.pos.x + row.x_offset(CharIndex(to));
            let passes = (to_end && index == last) || range.end > end && row.ends_with_newline;
            if passes {
                right += 6.0;
            }
            if right > left {
                output.push(Rect::from_min_max(
                    pos2(left, rect.top()),
                    pos2(right, rect.bottom()),
                ));
            }
        }
        start += row.char_count_including_newline().0;
    }
    output
}
