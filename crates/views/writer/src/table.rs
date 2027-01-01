//! Строки и ячейки таблицы. Если строка или группа объединений не помещается
//! даже на пустой странице, переносим её по частям.

mod split;
pub(crate) use split::Fragment;

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use egui::{Rect, pos2, vec2};
use ro_pages::Block;
use ro_writer::{Alignment, BorderSide, CellAlign, CellArea, Document, Fill, Place, Table};

use crate::layout::{Cell, Flow, Owner, Piece, gaps, row_top};
use crate::paper::Paper;
use crate::shape::{Shaper, twips};

#[cfg(test)]
mod tests;

/// Ячейки и тексты одной строки: номера в `cells` и `placed`. Их места
/// отсчитаны от верха строки.
#[derive(Default)]
pub(crate) struct Line {
    height: f32,
    /// Первая строка после всех вертикальных объединений с этой строки.
    until: usize,
    pub cells: Vec<usize>,
    pub texts: Vec<usize>,
}

/// Строки заголовка для повтора на следующих страницах.
pub(crate) struct Heading {
    pub height: f32,
    /// Места отсчитаны от верха заголовка.
    pub cells: Vec<Cell>,
    pub pieces: Vec<(usize, Piece)>,
}

/// Что стоит в ячейке по порядку.
enum Part {
    Text(usize),
    Table(u32, Range<usize>),
}

/// Место таблицы по горизонтали: левый край и доступная ширина.
#[derive(Clone, Copy)]
struct Room {
    x: f32,
    width: f32,
}

impl Flow<'_> {
    pub fn table(
        &mut self,
        shaper: &mut Shaper<'_>,
        number: u32,
        range: Range<usize>,
        paper: Paper,
    ) {
        let x = paper.sheet.left;
        let width = paper.width(0);
        let Some(table) = shaper.document.tables.get(number as usize) else {
            for index in range {
                self.body(shaper, index, x, width);
            }
            return;
        };
        let mut lines = self.lines(shaper, table, number, range, Room { x, width });
        // Не повторяем всю таблицу или часть вертикального объединения.
        let count = table.heading_rows() as usize;
        let count = if count < lines.len() && lines[..count].iter().all(|l| l.until <= count) {
            count
        } else {
            0
        };
        let capacity = paper.sheet.body_height();
        let heading = (count > 0)
            .then(|| self.heading(&lines[..count]))
            .filter(|heading| heading.height < capacity)
            .map(Arc::new);
        let mut row = 0;
        while row < lines.len() {
            let end = group_end(&lines, row, count);
            let heading = heading.as_ref().filter(|_| row >= count).cloned();
            let repeat = heading.as_ref().map_or(0.0, |heading| heading.height);
            let room = capacity - repeat;
            let height = lines[row..end].iter().map(|line| line.height).sum::<f32>();
            let mut line = std::mem::take(&mut lines[row]);
            let mut bands = Vec::new();
            if height > room {
                bands.push(0.0..line.height);
            }
            for other in &mut lines[row + 1..end] {
                self.lower(other, line.height);
                if height > room {
                    bands.push(line.height..line.height + other.height);
                }
                line.height += other.height;
                line.cells.append(&mut other.cells);
                line.texts.append(&mut other.texts);
            }
            let keep = row == 0 && end == count && height <= room;
            if bands.is_empty() {
                self.row_block(line.into(), heading, keep);
            } else {
                for part in self.layout.split_row(line, bands, room) {
                    self.row_block(part, heading.clone(), false);
                }
            }
            row = end;
        }
    }

    fn row_block(&mut self, line: Fragment, heading: Option<Arc<Heading>>, keep: bool) {
        let notes = line.texts.iter().flat_map(|&(text, part)| {
            let rows = self.layout.placed[text].pieces[part].rows.clone();
            self.note_heights(text, rows)
        });
        self.blocks.push(Block {
            rows: vec![line.height],
            is_solid: true,
            keeps_with_next: keep,
            heading: heading.as_ref().map_or(0.0, |heading| heading.height),
            notes: vec![notes.sum()],
            ..Block::default()
        });
        self.owners.push(Owner::Row(line, heading));
    }

    /// Вёрстка строк таблицы без деления на страницы.
    fn lines(
        &mut self,
        shaper: &mut Shaper<'_>,
        table: &Table,
        number: u32,
        range: Range<usize>,
        room: Room,
    ) -> Vec<Line> {
        let edges = columns(table, shaper.scale, room.width);
        // До версии 2013 Word сдвигал таблицу влево, чтобы её текст стоял
        // вровень с абзацами. Теперь у поля стоит сама граница.
        let is_shifted = shaper.document.has_old_tables && table.place == Place::Body;
        let shift = if is_shifted {
            twips(table.margins.0[0], shaper.scale)
        } else {
            0.0
        };
        let free = room.width - edges.last().copied().unwrap_or(0.0);
        let x = room.x
            + match table.align {
                Alignment::Center => free * 0.5,
                Alignment::End => free,
                Alignment::Start | Alignment::Justify => twips(table.indent, shaper.scale) - shift,
            };
        let cells = contents(shaper.document, number, range);
        let last = cells.keys().map(|(row, _)| *row).max().unwrap_or(0);
        let rows = table.rows.max(last + 1);
        let line = |row| Line {
            height: twips(table.row_height(row) as i32, shaper.scale),
            ..Line::default()
        };
        let mut lines: Vec<Line> = (0..rows).map(line).collect();
        let mut frames = Vec::new();
        let mut merged = Vec::new();
        for ((row, column), parts) in cells {
            let (rows, span) = table.spans.get(&(row, column)).copied().unwrap_or((1, 1));
            let area = CellArea {
                row,
                column,
                rows: rows.max(1),
                columns: span.max(1),
            };
            let edge = |column: u32| edges[(column as usize).min(edges.len() - 1)];
            let (left, right) = (x + edge(column), x + edge(column + area.columns));
            let cell = self.layout.cells.len();
            self.layout.cells.push(Cell {
                edges: table.cell_edges(&area),
                fill: table.cell_look(row, column).fill.and_then(Fill::color),
                page: 0,
                rect: Rect::from_min_max(pos2(left, 0.0), pos2(right, 0.0)),
                copied: None,
            });
            let [before, top, after, bottom] = table
                .cell_margins(row, column)
                .0
                .map(|value| twips(value, shaper.scale));
            let inner = Room {
                x: left + before,
                width: (right - left - before - after).max(8.0),
            };
            // Рамку рисуем по оси границы. Внутри ячейки остаётся по
            // половине каждой горизонтальной линии, включая общую с соседом.
            // При скрытии границ таблицы сохраняем место под линию.
            let half = |side: BorderSide, inside: bool| {
                let rule = if inside { BorderSide::Horizontal } else { side };
                self.layout.cells[cell].edges[side as usize]
                    .or_else(|| {
                        (table.borders.side(rule) == Some(false))
                            .then_some(table.border_styles[rule as usize])
                    })
                    .map_or(0.0, |edge| f32::from(edge.eighths) * shaper.scale / 16.)
            };
            let padding = (
                top + half(BorderSide::Top, row > 0),
                bottom + half(BorderSide::Bottom, row + area.rows < table.rows),
            );
            let mut content = self.cell(shaper, padding, parts, (cell, inner));
            let align = table.cell_align(row, column);
            let own = (align != CellAlign::Top).then(|| Line {
                height: content.height,
                cells: content.cells.clone(),
                texts: content.texts.clone(),
                ..Line::default()
            });
            let row = row as usize;
            let until = (row + area.rows as usize).min(lines.len());
            if until > row + 1 {
                merged.push((row, until, content.height));
                lines[row].until = lines[row].until.max(until);
            } else {
                lines[row].height = lines[row].height.max(content.height);
            }
            lines[row].cells.push(cell);
            lines[row].cells.append(&mut content.cells);
            lines[row].texts.append(&mut content.texts);
            frames.push((cell, row..until, align, own));
        }
        // Сначала учитываем высоту обычных ячеек во всех столбцах.
        // Добавляем лишь недостающее место к последней строке объединения.
        merged.sort_unstable_by_key(|&(_, end, _)| end);
        for (start, end, height) in merged {
            let known: f32 = lines[start..end].iter().map(|line| line.height).sum();
            lines[end - 1].height += (height - known).max(0.0);
        }
        for (cell, rows, align, own) in frames {
            let full: f32 = lines[rows].iter().map(|line| line.height).sum();
            self.layout.cells[cell].rect.max.y = full;
            if let Some(own) = own {
                let share = if align == CellAlign::Center { 0.5 } else { 1.0 };
                self.lower(&own, (full - own.height).max(0.0) * share);
            }
        }
        lines
    }

    /// Содержимое ячейки. Места отсчитываются от её верха.
    fn cell(
        &mut self,
        shaper: &mut Shaper<'_>,
        (top, bottom): (f32, f32),
        parts: Vec<Part>,
        (cell, room): (usize, Room),
    ) -> Line {
        let mut output = Line::default();
        let mut y = top;
        let mut previous = 0.0;
        for part in parts {
            let index = match part {
                Part::Text(index) => index,
                Part::Table(number, range) => {
                    let Some(inner) = shaper.document.tables.get(number as usize) else {
                        continue;
                    };
                    for line in self.lines(shaper, inner, number, range, room) {
                        self.lower(&line, y);
                        y += line.height;
                        output.cells.extend(line.cells);
                        output.texts.extend(line.texts);
                    }
                    previous = 0.0;
                    continue;
                }
            };
            let placed = self.text(shaper, index, room.x, room.width);
            let (above, below) = gaps(shaper, index, previous);
            y += above;
            let entry = &mut self.layout.placed[placed];
            let height = row_top(&entry.galley, usize::MAX);
            entry.cell = Some(cell);
            entry.pieces.push(Piece {
                shift: 0.0,
                page: 0,
                y,
                height,
                from: 0.0,
                rows: 0..entry.galley.rows.len(),
                is_copy: false,
            });
            previous = below;
            y += height + previous;
            output.texts.push(placed);
        }
        output.height = y + bottom;
        output
    }

    /// Опускает строку вложенной таблицы на её место в ячейке.
    fn lower(&mut self, line: &Line, y: f32) {
        for cell in &line.cells {
            let rect = &mut self.layout.cells[*cell].rect;
            *rect = rect.translate(vec2(0.0, y));
        }
        for text in &line.texts {
            for piece in &mut self.layout.placed[*text].pieces {
                piece.y += y;
            }
        }
    }

    fn heading(&self, lines: &[Line]) -> Heading {
        let mut output = Heading {
            height: 0.0,
            cells: Vec::new(),
            pieces: Vec::new(),
        };
        for line in lines {
            let y = output.height;
            output.cells.extend(line.cells.iter().map(|index| {
                let cell = self.layout.cells[*index];
                Cell {
                    rect: cell.rect.translate(vec2(0.0, y)),
                    copied: Some(*index),
                    ..cell
                }
            }));
            for text in &line.texts {
                let pieces = self.layout.placed[*text].pieces.iter();
                output.pieces.extend(pieces.map(|piece| {
                    let piece = Piece {
                        y: piece.y + y,
                        is_copy: true,
                        ..piece.clone()
                    };
                    (*text, piece)
                }));
            }
            output.height += line.height;
        }
        output
    }
}

/// Объединения в разных столбцах могут перекрываться по вертикали.
fn group_end(lines: &[Line], start: usize, heading: usize) -> usize {
    let mut end = (start + 1).max(heading);
    let mut row = start;
    while row < end {
        end = end.max(lines[row].until);
        row += 1;
    }
    end
}

/// Абзацы и вложенные таблицы каждой ячейки по порядку.
fn contents(
    document: &Document,
    number: u32,
    range: Range<usize>,
) -> BTreeMap<(u32, u32), Vec<Part>> {
    let mut cells: BTreeMap<(u32, u32), Vec<Part>> = BTreeMap::new();
    for index in range {
        let Some((inner, (row, column))) = owner(document, number, index) else {
            continue;
        };
        let parts = cells.entry((row, column)).or_default();
        match (inner, parts.last_mut()) {
            (None, _) => parts.push(Part::Text(index)),
            (Some(inner), Some(Part::Table(known, range))) if *known == inner => {
                range.end = index + 1;
            }
            (Some(inner), _) => parts.push(Part::Table(inner, index..index + 1)),
        }
    }
    cells
}

/// Ячейка таблицы, в которой лежит абзац, и вложенная таблица, если он в ней.
fn owner(document: &Document, number: u32, index: usize) -> Option<(Option<u32>, (u32, u32))> {
    let mut place = document.paragraphs().get(index)?.place;
    let mut inner = None;
    loop {
        let Place::Cell { table, row, column } = place else {
            return None;
        };
        if table == number {
            return Some((inner, (row, column)));
        }
        // Внешняя таблица всегда начинается раньше вложенной.
        let next = document.tables.get(table as usize)?.place;
        if matches!(next, Place::Cell { table: outer, .. } if outer >= table) {
            return None;
        }
        (inner, place) = (Some(table), next);
    }
}

/// Границы столбцов от левого края таблицы.
fn columns(table: &Table, scale: f32, width: f32) -> Vec<f32> {
    let count = table.columns.max(1) as usize;
    let known: Vec<f32> = (0..count)
        .map(|column| table.widths.get(column).copied().unwrap_or(0))
        .map(|value| twips(value.min(1 << 20) as i32, scale))
        .collect();
    let total: f32 = known.iter().sum();
    let is_complete = known.iter().all(|value| *value > 0.0);
    let mut edges = vec![0.0];
    let mut x = 0.0;
    for value in &known {
        x += match is_complete {
            true => value * (width / total).min(1.0),
            false => width / count as f32,
        };
        edges.push(x);
    }
    edges
}
