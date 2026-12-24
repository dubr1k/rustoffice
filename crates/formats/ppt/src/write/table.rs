//! Таблица группой: прямоугольники ячеек, поверх них линии границ.

use ro_slides::figures::Figure;
use ro_slides::shapes::{Geometry, Line, Look};
use ro_slides::{Flow, Frame, LevelStyle, Shape, TextParagraph, resolve_levels};

use super::page::Page;
use super::shapes::{OTHER, body};
use crate::ids;

/// Границы одной линии сетки: по отрезку на строку или столбец.
type Edges = Vec<Option<Line>>;

/// Места линий сетки по размерам строк или столбцов.
fn grid(start: i64, sizes: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut at = start;
    let mut output = vec![start];
    for size in sizes {
        at += size.max(0);
        output.push(at);
    }
    output
}

/// Подряд идущие отрезки одного вида: начало, конец и линия.
fn joined(edges: &Edges) -> Vec<(usize, usize, &Line)> {
    let mut output: Vec<(usize, usize, &Line)> = Vec::new();
    for (at, line) in edges.iter().enumerate() {
        let Some(line) = line.as_ref().filter(|line| !line.is_none()) else {
            continue;
        };
        match output.last_mut() {
            Some((_, end, known)) if *end == at && *known == line => *end = at + 1,
            _ => output.push((at, at + 1, line)),
        }
    }
    output
}

impl Page<'_, '_> {
    pub fn table(&mut self, own: &Shape, depth: usize) -> Vec<u8> {
        let mut output = Vec::new();
        let Some(table) = own.table.as_ref().filter(|_| depth < 16) else {
            return output;
        };
        let deck = self.book.deck;
        let style = deck
            .table_styles
            .iter()
            .find(|style| style.id == table.style);
        let base = deck.masters.first();
        let base = base.map(|master| resolve_levels(&master.other));
        let base = base.unwrap_or_default();
        let across = grid(own.frame.x, table.widths.iter().copied());
        let down = grid(own.frame.y, table.rows.iter().map(|row| row.height));
        let (columns, rows) = (across.len() - 1, down.len() - 1);
        let mut level: Vec<Edges> = vec![vec![None; columns]; rows + 1];
        let mut upright: Vec<Edges> = vec![vec![None; rows]; columns + 1];
        for (row, line) in table.rows.iter().enumerate() {
            for (column, cell) in line.cells.iter().enumerate().take(columns) {
                if cell.is_covered {
                    continue;
                }
                let look = table.look(style, row, column);
                let right = (column + cell.span.0.max(1) as usize).min(columns);
                let bottom = (row + cell.span.1.max(1) as usize).min(rows);
                let frame = Frame::new(
                    across[column],
                    down[row],
                    across[right] - across[column],
                    down[bottom] - down[row],
                );
                let [left, top, end, below] = look.borders;
                let set = |edge: &mut Option<Line>, line: &Option<Line>| {
                    if line.is_some() {
                        edge.clone_from(line);
                    }
                };
                for (y, line) in [(row, &top), (bottom, &below)] {
                    for edge in &mut level[y][column..right] {
                        set(edge, line);
                    }
                }
                for (x, line) in [(column, &left), (right, &end)] {
                    for edge in &mut upright[x][row..bottom] {
                        set(edge, line);
                    }
                }
                let figure = Figure {
                    geometry: Geometry::default(),
                    look: Look {
                        fill: look.fill,
                        ..Look::default()
                    },
                    rotation: 0,
                    flips: (false, false),
                    is_line: false,
                    is_text_box: false,
                    body: Some(body(cell.anchor, cell.insets, true, Flow::Horizontal)),
                };
                let is_empty = cell.text.iter().all(TextParagraph::is_empty);
                let words = (!is_empty).then(|| {
                    let levels: Vec<LevelStyle> = base
                        .iter()
                        .map(|level| LevelStyle {
                            style: look.style.over(&level.style),
                            ..level.clone()
                        })
                        .collect();
                    self.words((OTHER, ids::NUMBER_FIELD), &cell.text, &levels, (0, 0))
                });
                self.part(&figure, &frame, words, &mut output);
            }
        }
        for (row, edges) in level.iter().enumerate() {
            for (from, to, line) in joined(edges) {
                let width = across[to] - across[from];
                self.edge(
                    line,
                    &Frame::new(across[from], down[row], width, 0),
                    &mut output,
                );
            }
        }
        for (column, edges) in upright.iter().enumerate() {
            for (from, to, line) in joined(edges) {
                let height = down[to] - down[from];
                let frame = Frame::new(across[column], down[from], 0, height);
                self.edge(line, &frame, &mut output);
            }
        }
        output
    }

    fn edge(&mut self, line: &Line, frame: &Frame, output: &mut Vec<u8>) {
        let figure = Figure {
            geometry: Geometry::preset("line"),
            look: Look {
                line: line.clone(),
                ..Look::default()
            },
            rotation: 0,
            flips: (false, false),
            is_line: true,
            is_text_box: false,
            body: None,
        };
        self.part(&figure, frame, None, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_slides::shapes::{Color, Fill};

    #[test]
    fn neighbour_edges_become_one_line() {
        let line = Line {
            fill: Fill::Solid(Color::rgb([1, 2, 3])),
            width: 12_700,
            ..Line::default()
        };
        let own = Some(line);
        let edges = vec![own.clone(), own.clone(), None, own];
        let joined: Vec<(usize, usize)> = joined(&edges)
            .iter()
            .map(|(from, to, _)| (*from, *to))
            .collect();
        assert_eq!(joined, [(0, 2), (3, 4)]);
        assert_eq!(grid(5, [10, 20].into_iter()), [5, 15, 35]);
    }
}
