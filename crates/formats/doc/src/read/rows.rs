//! Строки таблиц: края ячеек, линии, заливка и объединения.

use ro_codecs::bytes::Bytes;
use ro_manuscript::{Align, CellPlan, Merge, RowPlan, VerticalAlign};

use super::look;
use super::paragraphs::distant;
use crate::prl::Prls;

/// Больше ячеек в строке Word не допускает.
const MAX_CELLS: usize = 63;

/// Стиль таблицы, если он назван.
pub(super) fn style(data: &[u8], stream: &[u8]) -> Option<u16> {
    let mut output = None;
    for (id, mut value) in Prls::new(data) {
        if id == 0x563A {
            output = value.u16();
        } else if let Some(own) = style_in(distant(id, &value, stream)) {
            output = Some(own);
        }
    }
    output
}

fn style_in(data: &[u8]) -> Option<u16> {
    let mut all = Prls::new(data);
    all.find(|(id, _)| *id == 0x563A)?.1.u16()
}

/// Накладывает правки строки.
pub(super) fn apply(data: &[u8], plan: &mut RowPlan, stream: &[u8]) {
    for (id, value) in Prls::new(data) {
        for (id, value) in Prls::new(distant(id, &value, stream)) {
            let _ = one(id, value, plan);
        }
        let _ = one(id, value, plan);
    }
}

/// Ячейки из участка: первая и та, что за последней.
fn cells<'a>(input: &mut Bytes, plan: &'a mut RowPlan) -> Option<&'a mut [CellPlan]> {
    let [first, end] = input.array()?;
    let end = usize::from(end).min(plan.cells.len());
    plan.cells.get_mut(usize::from(first).min(end)..end)
}

/// Порядок сторон в файле — сверху, слева, снизу, справа, а в общем описании —
/// сверху, справа, снизу, слева.
const SIDES: [usize; 4] = [0, 3, 2, 1];

fn one(id: u16, mut value: Bytes, plan: &mut RowPlan) -> Option<()> {
    match id {
        0x5400 | 0x548A => {
            plan.align = match value.u16()? {
                1 => Some(Align::Center),
                2 => Some(Align::End),
                _ => Some(Align::Start),
            };
        }
        0x9601 => {
            // Сдвигает всю строку вместе с краями ячеек.
            let left = i32::from(value.i16()?) - plan.gap;
            let shift = left - plan.left;
            plan.left = left;
            for cell in &mut plan.cells {
                cell.right += shift;
            }
        }
        0x9602 => plan.gap = i32::from(value.i16()?).max(0),
        0x3404 => plan.is_heading = value.u8()? != 0,
        0x9407 => plan.height = i32::from(value.i16()?),
        0xD608 => define(value, plan)?,
        0xD605 => {
            for side in [0, 3, 2, 1, 4, 5] {
                plan.edges[side] = look::old_edge(&mut value)?.or(plan.edges[side]);
            }
        }
        0xD613 => {
            for side in [0, 3, 2, 1, 4, 5] {
                plan.edges[side] = look::edge(&mut value)?.or(plan.edges[side]);
            }
        }
        0xD609 => {
            for cell in &mut plan.cells {
                cell.fill = look::old_shade(&mut value)?;
            }
        }
        // Старые записи и три более новых по 22 ячейки (как при записи DOC).
        0xD612 | 0xD616 | 0xD60C | 0xD670..=0xD672 => {
            let first = match id {
                0xD612 | 0xD670 => 0,
                0xD616 | 0xD671 => 22,
                _ => 44,
            };
            for cell in plan.cells.iter_mut().skip(first) {
                cell.fill = look::shade(&mut value)?;
            }
        }
        0xD62D => {
            let cells = cells(&mut value, plan)?;
            let fill = look::shade(&mut value)?;
            cells.iter_mut().for_each(|cell| cell.fill = fill);
        }
        0xD620 | 0xD62F => {
            let cells = cells(&mut value, plan)?;
            let sides = value.u8()?;
            let edge = match id {
                0xD620 => look::old_edge(&mut value)?,
                _ => look::edge(&mut value)?,
            };
            for cell in cells {
                for (bit, side) in SIDES.into_iter().enumerate() {
                    if sides >> bit & 1 != 0 {
                        cell.edges[side] = edge;
                    }
                }
            }
        }
        0xD61A..=0xD61D => {
            let side = SIDES[usize::from(id - 0xD61A)];
            for cell in &mut plan.cells {
                let color = look::color(&mut Bytes::new(value.take(4)?));
                if let Some(edge) = &mut cell.edges[side] {
                    edge.color = color.or(edge.color);
                }
            }
        }
        0x5624 => {
            let cells = cells(&mut value, plan)?;
            cells
                .iter_mut()
                .skip(1)
                .for_each(|cell| cell.is_joined = true);
        }
        0x5625 => {
            let cells = cells(&mut value, plan)?;
            cells.iter_mut().for_each(|cell| cell.is_joined = false);
        }
        0xD62B => {
            let [index, merge] = value.array()?;
            plan.cells.get_mut(usize::from(index))?.merge = merged(merge);
        }
        0xD62C => {
            let cells = cells(&mut value, plan)?;
            let align = vertical(value.u8()?);
            cells.iter_mut().for_each(|cell| cell.align = align);
        }
        0xD632 => {
            let cells = cells(&mut value, plan)?;
            for cell in cells {
                padding(value, &mut cell.margins)?;
            }
        }
        0xD634 | 0xD63E => {
            value.skip(2)?;
            padding(value, &mut plan.margins)?;
        }
        _ => {}
    }
    Some(())
}

fn padding(mut value: Bytes, margins: &mut [Option<i32>; 4]) -> Option<()> {
    let [sides, unit] = value.array()?;
    let raw = value.u16()?;
    let width = match unit {
        0 => 0,
        3 => i32::from(raw),
        _ => return None,
    };
    for (bit, side) in SIDES.into_iter().enumerate() {
        if sides >> bit & 1 != 0 {
            margins[side] = Some(width);
        }
    }
    Some(())
}

fn merged(raw: u8) -> Merge {
    match raw & 3 {
        1 => Merge::Below,
        2 | 3 => Merge::Start,
        _ => Merge::None,
    }
}

fn vertical(raw: u8) -> VerticalAlign {
    match raw & 3 {
        1 => VerticalAlign::Center,
        2 => VerticalAlign::Bottom,
        _ => VerticalAlign::Top,
    }
}

fn define(mut value: Bytes, plan: &mut RowPlan) -> Option<()> {
    let count = usize::from(value.u8()?).min(MAX_CELLS);
    plan.left = i32::from(value.i16()?);
    plan.cells.clear();
    for _ in 0..count {
        plan.cells.push(CellPlan {
            right: i32::from(value.i16()?),
            ..CellPlan::default()
        });
    }
    for cell in &mut plan.cells {
        // Описаний бывает меньше, чем ячеек: остальные обычные.
        let flags = value.u16()?;
        value.skip(2)?;
        cell.is_joined = flags & 3 == 1;
        cell.merge = merged((flags >> 5) as u8);
        cell.align = vertical((flags >> 7) as u8);
        for side in SIDES {
            cell.edges[side] = look::old_edge(&mut value)?;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_shading_records_override_the_older_palette_in_all_three_groups() {
        let mut plan = RowPlan {
            cells: vec![CellPlan::default(); 63],
            ..RowPlan::default()
        };
        for (code, index) in [(0x70, 0), (0x71, 22), (0x72, 44)] {
            plan.cells[index].fill = Some([255, 0, 0]);
            apply(
                &[code, 0xD6, 10, 0, 0, 0, 255, 31, 52, 75, 0, 0, 0],
                &mut plan,
                &[],
            );
            assert_eq!(plan.cells[index].fill, Some([31, 52, 75]));
            assert_eq!(plan.cells[index + 1].fill, None);
        }
    }

    #[test]
    fn padding_applies_to_the_requested_sides_of_the_cell_range_only() {
        let mut plan = RowPlan {
            cells: vec![CellPlan::default(); 3],
            ..RowPlan::default()
        };
        apply(
            &[
                0x34, 0xD6, 6, 0, 1, 15, 3, 72, 0, // все стороны строки
                0x32, 0xD6, 6, 1, 3, 3, 3, 0xF8,
                1, // сверху и слева, кроме первой ячейки
                0x32, 0xD6, 6, 1, 2, 2, 3, 0, 0, // у второй слева ноль
                0x32, 0xD6, 6, 3, 1, 15, 3, 5, 0, // обратный диапазон
                0x32, 0xD6, 4, 0, 3, 15, 3, // нет размера
            ],
            &mut plan,
            &[],
        );
        assert_eq!(plan.margins, [Some(72); 4]);
        assert_eq!(plan.cells[0].margins, [None; 4]);
        assert_eq!(plan.cells[1].margins, [Some(504), None, None, Some(0)]);
        assert_eq!(plan.cells[2].margins, [Some(504), None, None, Some(504)]);
    }

    #[test]
    fn a_row_with_two_cells_is_described() {
        let mut data = vec![0x08, 0xD6, 0, 0, 2];
        for edge in [0_i16, 1000, 3000] {
            data.extend(edge.to_le_bytes());
        }
        // Первая ячейка начинает объединение вниз, у второй описания нет.
        data.extend(0x0060_u16.to_le_bytes());
        data.extend([0; 18]);
        let size = data.len() as u16 - 4 + 1;
        data[2..4].copy_from_slice(&size.to_le_bytes());
        let mut plan = RowPlan::default();
        apply(&data, &mut plan, &[]);
        let rights: Vec<i32> = plan.cells.iter().map(|cell| cell.right).collect();
        assert_eq!((plan.left, rights), (0, vec![1000, 3000]));
        assert_eq!(plan.cells[0].merge, Merge::Start);
        assert_eq!(plan.cells[1].merge, Merge::None);
    }
}
