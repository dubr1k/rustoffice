//! Таблицы: у каждой строки своё описание краёв, линий и заливки. Оно лежит
//! у знака, который заканчивает строку.

use std::borrow::Cow;

use ro_codecs::bytes::Put;
use ro_manuscript::{Align, Block, Cell, Merge, Row, Table, VerticalAlign};

use super::loss::Loss;
use super::prls::{Prls, length, size};
use super::story::Mark;
use super::{Writer, look};

/// Больше ячеек в строке Word не допускает.
const MAX_CELLS: usize = 63;
/// Заливку перечисляют по столько ячеек.
const SHADES: usize = 22;
/// Порядок сторон в файле — сверху, слева, снизу, справа.
const SIDES: [usize; 4] = [0, 3, 2, 1];

impl Writer<'_> {
    pub fn table(&mut self, table: &Table, depth: u8) {
        for row in table.rows.iter().filter(|row| !row.cells.is_empty()) {
            let cells = self.fitted(row);
            for cell in cells.iter() {
                self.blocks(&cell.blocks, depth, Mark::Cell);
            }
            let prls = describe(table, row, &cells);
            self.end_row(depth, prls);
        }
    }

    /// Ячейки строки. Лишние отдают содержимое последней.
    fn fitted<'a>(&mut self, row: &'a Row) -> Cow<'a, [Cell]> {
        if row.cells.len() <= MAX_CELLS {
            return Cow::Borrowed(&row.cells);
        }
        self.losses.add(Loss::Cells);
        let (kept, rest) = row.cells.split_at(MAX_CELLS);
        let mut kept = kept.to_vec();
        if let Some(last) = kept.last_mut() {
            let blocks = rest.iter().flat_map(|cell| cell.blocks.iter().cloned());
            last.blocks.extend(blocks.collect::<Vec<Block>>());
            last.columns += rest.iter().map(|cell| cell.columns.max(1)).sum::<usize>();
            last.merge = Merge::None;
        }
        Cow::Owned(kept)
    }
}

fn describe(table: &Table, row: &Row, cells: &[Cell]) -> Prls {
    let mut output = Prls::default();
    let align = match table.align {
        Some(Align::Center) => 1,
        Some(Align::End) => 2,
        _ => 0,
    };
    output.word(0x5400, align);
    let margins = table.margins.unwrap_or([0, 108, 0, 108]);
    output.length(0x9602, margins[1].saturating_add(margins[3]) / 2);
    if row.is_heading {
        output.byte(0x3404, 1);
    }
    if let Some((height, is_exact)) = row.height {
        output.length(0x9407, if is_exact { -height } else { height });
    }
    let edges = edges(table, cells);
    let whole = edges.last().map_or(0, |last| last - edges[0]);
    // Ширина таблицы в двадцатых долях пункта.
    output.0.put_u16(0xF614);
    output.0.put_u8(3);
    output.0.put_u16(size(whole));
    define(&edges, cells, &mut output);
    for (bit, side) in SIDES.into_iter().enumerate() {
        let [low, high] = size(margins[side]).to_le_bytes();
        output.data(0xD634, &[0, 1, 1 << bit, 3, low, high]);
    }
    // После полей строки задаём исключения для смежных ячеек одним диапазоном.
    for (bit, side) in SIDES.into_iter().enumerate() {
        let mut first = 0;
        for group in cells.chunk_by(|a, b| a.margins[side] == b.margins[side]) {
            let end = first + group.len();
            if let Some(width) = group[0].margins[side] {
                let [low, high] = size(width).to_le_bytes();
                output.data(0xD632, &[first as u8, end as u8, 1 << bit, 3, low, high]);
            }
            first = end;
        }
    }
    // Точные цвета линий по сторонам.
    for (id, side) in (0xD61A..).zip(SIDES) {
        if cells.iter().any(|cell| cell.edges[side].is_some()) {
            let mut colors = Vec::new();
            for cell in cells {
                let edge = cell.edges[side].and_then(|edge| edge.color);
                colors.put_u32(look::color(edge));
            }
            output.data(id, &colors);
        }
    }
    if cells.iter().any(|cell| cell.fill.is_some()) {
        shades(cells, &mut output);
    }
    output
}

/// Левый край строки и правые края ячеек. Они не убывают.
fn edges(table: &Table, cells: &[Cell]) -> Vec<i32> {
    let mut output = vec![i32::from(length(table.indent))];
    let mut column = 0;
    for cell in cells {
        column += cell.columns.max(1);
        let known: i32 = table.widths.iter().take(column).sum();
        // Ячейки за пределами сетки получают обычную ширину.
        let extra = column.saturating_sub(table.widths.len()) as i32 * 1440;
        let last = output.last().copied().unwrap_or_default();
        let right = table.indent.saturating_add(known).saturating_add(extra);
        output.push(i32::from(length(right)).max(last));
    }
    output
}

fn define(edges: &[i32], cells: &[Cell], output: &mut Prls) {
    let mut data = vec![cells.len() as u8];
    for edge in edges {
        data.put(&length(*edge).to_le_bytes());
    }
    for (index, cell) in cells.iter().enumerate() {
        let merge = match cell.merge {
            Merge::None => 0,
            Merge::Below => 1,
            Merge::Start => 3,
        };
        let align = match cell.align {
            VerticalAlign::Top => 0,
            VerticalAlign::Center => 1,
            VerticalAlign::Bottom => 2,
        };
        // Ширина ячейки записана в двадцатых долях пункта.
        data.put_u16(merge << 5 | align << 7 | 3 << 9);
        data.put_u16(size(edges[index + 1] - edges[index]));
        for side in SIDES {
            let edge = cell.edges[side].as_ref();
            data.put(&edge.map_or([0; 4], look::old_edge));
        }
    }
    output.0.put_u16(0xD608);
    output.0.put_u16(data.len() as u16 + 1);
    output.0.put(&data);
}

/// Заливка дважды: для Word 2000 и для следующих версий.
fn shades(cells: &[Cell], output: &mut Prls) {
    for ids in [[0xD612, 0xD616, 0xD60C], [0xD670, 0xD671, 0xD672]] {
        for (id, cells) in ids.into_iter().zip(cells.chunks(SHADES)) {
            let mut data = Vec::new();
            cells
                .iter()
                .for_each(|cell| data.put(&look::shade(cell.fill)));
            output.data(id, &data);
        }
    }
}
