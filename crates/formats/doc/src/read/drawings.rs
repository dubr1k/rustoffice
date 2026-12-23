//! Рисунки и надписи поверх текста: где лежат их описания.

use std::collections::{HashMap, HashSet};

use ro_codecs::bytes::Bytes;
use ro_manuscript::{Place, Wrap};
use ro_odraw::{Records, Shape, Store, shapes};

use crate::fib::{Fib, Part, place};
use crate::plc::Plc;

/// Место фигуры на странице.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spot {
    pub shape: u32,
    /// Лево, верх, право и низ.
    pub sides: [i32; 4],
    /// От чего считаются отступы: ноль — поле, единица — край страницы.
    pub from: [u16; 2],
    pub wrap: Wrap,
}

#[derive(Debug, Default)]
pub(super) struct Drawings<'a> {
    pub store: Store,
    shapes: HashMap<u32, Shape<'a>>,
    /// Фигуры по месту их знака в тексте.
    spots: HashMap<u32, Spot>,
    /// Надписи, которые уже прочитаны.
    used: HashSet<(bool, usize)>,
}

impl<'a> Drawings<'a> {
    pub fn read(fib: &Fib, table: &'a [u8], stream: &[u8]) -> Self {
        let data = fib.slice(table, place::DRAWINGS);
        let mut output = Self {
            store: Store::read(data, stream),
            ..Self::default()
        };
        let mut records = Records::new(data);
        records.next();
        let mut at = records.position();
        // Дальше рисунки основного текста и колонтитулов, перед каждым стоит
        // байт с номером части.
        while let Some(rest) = data.get(at + 1..).filter(|rest| !rest.is_empty()) {
            let mut own = Records::new(rest);
            let Some(record) = own.next() else {
                break;
            };
            for shape in shapes(record.data) {
                output.shapes.insert(shape.id, shape);
            }
            at += 1 + own.position();
        }
        for (part, index) in [
            (Part::Main, place::SHAPES),
            (Part::Headers, place::HEADER_SHAPES),
        ] {
            let (start, end) = fib.part(part);
            for (at, input) in Plc::new(fib.slice(table, index), 26).iter() {
                let at = start.saturating_add(at);
                if let Some(spot) = spot(input).filter(|_| at < end) {
                    output.spots.insert(at, spot);
                }
            }
        }
        output
    }

    /// Забирает фигуру у знака: второй раз она не встретится.
    pub fn take(&mut self, at: u32) -> Option<(Spot, Shape<'a>)> {
        let spot = self.spots.remove(&at)?;
        Some((spot, self.shapes.remove(&spot.shape)?))
    }

    /// Первый ли раз встретилась надпись с этим номером.
    pub fn is_new_box(&mut self, is_header: bool, index: usize) -> bool {
        self.used.insert((is_header, index))
    }
}

fn spot(mut input: Bytes) -> Option<Spot> {
    let shape = input.u32()?;
    let mut sides = [0; 4];
    for side in &mut sides {
        *side = input.i32()?;
    }
    let flags = input.u16()?;
    let is_behind = flags & 0x4000 != 0;
    Some(Spot {
        shape,
        sides,
        from: [flags >> 1 & 3, flags >> 3 & 3],
        wrap: match flags >> 5 & 0x0F {
            1 => Wrap::Above,
            3 if is_behind => Wrap::Behind,
            3 => Wrap::Front,
            _ => Wrap::Around,
        },
    })
}

impl Spot {
    /// Размер рамки в двадцатых долях пункта.
    pub fn size(&self) -> (i32, i32) {
        let [left, top, right, bottom] = self.sides;
        let side = |start: i32, end: i32| end.saturating_sub(start).clamp(1, 31_680);
        (side(left, right), side(top, bottom))
    }

    /// Отступы от поля и абзаца. `margins` — левое и верхнее поля страницы.
    pub fn place(&self, margins: (i32, i32)) -> Place {
        let own = |side: usize, margin: i32| {
            let from_edge = self.from[side] == 1;
            self.sides[side].saturating_sub(if from_edge { margin } else { 0 })
        };
        Place::Floating {
            left: own(0, margins.0),
            top: own(1, margins.1),
            wrap: self.wrap,
        }
    }
}
