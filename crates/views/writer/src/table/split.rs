//! Разрыв высокой строки или группы вертикальных объединений. Исходная
//! геометрия известна целиком. Границы выбираем до расстановки на листах,
//! чтобы движок пагинации учёл повтор заголовка и сноски каждой части.

use std::ops::Range;

use super::Line;
use crate::layout::{Cell, Layout, Piece, row_top};

/// Номера ячеек и пар (абзац, часть абзаца) в одной части группы.
#[derive(Default)]
pub(crate) struct Fragment {
    pub height: f32,
    pub cells: Vec<usize>,
    pub texts: Vec<(usize, usize)>,
}

impl From<Line> for Fragment {
    fn from(line: Line) -> Self {
        Self {
            height: line.height,
            cells: line.cells,
            texts: line.texts.into_iter().map(|text| (text, 0)).collect(),
        }
    }
}

impl Layout {
    pub(super) fn split_row(
        &mut self,
        line: Line,
        mut bands: Vec<Range<f32>>,
        room: f32,
    ) -> Vec<Fragment> {
        // По возможности оставляем соседние ячейки целыми. Участки выше
        // листа приходится делить уже по строкам текста.
        bands.retain(|span| span.end - span.start <= room);
        for &text in &line.texts {
            let placed = &self.placed[text];
            let y = placed.pieces[0].y;
            let top = |row| y + row_top(&placed.galley, row);
            bands.extend((0..placed.galley.rows.len()).map(|r| top(r)..top(r + 1)));
        }
        let cuts = cuts(bands, line.height, room);
        if cuts.len() < 2 {
            return vec![line.into()];
        }
        let mut parts: Vec<_> = cuts
            .iter()
            .map(|span| Fragment {
                height: span.end - span.start,
                ..Fragment::default()
            })
            .collect();

        // Если высоты строк в соседних столбцах отличаются, низ первой
        // части может быть ниже начала второй. Каждый знак относится только
        // к одной части, по координате верха своей строки.
        let page = |y: f32| {
            cuts.partition_point(|part| part.start <= y)
                .saturating_sub(1)
        };
        for text in line.texts {
            let placed = &mut self.placed[text];
            let y = placed.pieces[0].y;
            placed.pieces.clear();
            let top = |row| row_top(&placed.galley, row);
            let mut first = 0;
            while first < placed.galley.rows.len() {
                let from = top(first);
                let part = page(y + from);
                let mut end = first + 1;
                while end < placed.galley.rows.len() && page(y + top(end)) == part {
                    end += 1;
                }
                parts[part].texts.push((text, placed.pieces.len()));
                placed.pieces.push(Piece {
                    rows: first..end,
                    from,
                    y: y + from - cuts[part].start,
                    height: top(end) - from,
                    page: 0,
                    shift: 0.,
                    is_copy: false,
                });
                first = end;
            }
        }

        // Продолжение рамки ведёт в ту же ячейку при щелчке и выделении.
        for index in line.cells {
            let cell = self.cells[index];
            let first = page(cell.rect.top());
            let end = cuts
                .partition_point(|part| part.start < cell.rect.bottom())
                .max(first + 1);
            for part in first..end {
                let mut rect = cell.rect;
                rect.min.y = (rect.min.y - cuts[part].start).max(0.);
                rect.max.y = (rect.max.y.min(cuts[part].end) - cuts[part].start).max(rect.min.y);
                let id = if part == first {
                    self.cells[index].rect = rect;
                    index
                } else {
                    self.cells.push(Cell {
                        rect,
                        copied: Some(index),
                        ..cell
                    });
                    self.cells.len() - 1
                };
                parts[part].cells.push(id);
            }
        }
        parts
    }
}

/// Все строки с одним верхним краем должны попасть вместе на один лист.
/// Число частей ограничено числом строк, даже при завышенных отступах.
fn cuts(mut bands: Vec<Range<f32>>, height: f32, room: f32) -> Vec<Range<f32>> {
    // Последняя строка должна войти вместе с нижним полем ячейки.
    if let Some(last) = bands.iter_mut().max_by(|a, b| a.start.total_cmp(&b.start)) {
        last.end = last.end.max(height);
    }
    bands.sort_unstable_by(|a, b| a.start.total_cmp(&b.start));
    let mut output = Vec::new();
    let mut start = 0.0;
    let mut bottom = 0.0_f32;
    for group in bands.chunk_by(|a, b| a.start == b.start) {
        let y = group[0].start;
        let end = group.iter().map(|band| band.end).fold(y, f32::max);
        if end > start + room + 0.01 && y > start {
            output.push(start..bottom.max(y));
            start = y;
        }
        bottom = bottom.max(end);
    }
    output.push(start..height.max(bottom));
    output
}
