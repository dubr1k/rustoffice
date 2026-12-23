//! Рисунки: в строке они лежат в потоке данных, поверх текста — в общем
//! хранилище документа.

use ro_codecs::bytes::Put;
use ro_manuscript::{Picture, Place, TextLook, Wrap};
use ro_odraw::write::{Blips, Drawn, container, drawing, picture_group, put};
use ro_odraw::{ANCHOR, DATA};
use ro_shapes::Crop;

use super::loss::Loss;
use super::prls::size;
use super::{Writer, plc};
use crate::fib::{Part, place};

const INLINE: u16 = 0x01;
const FLOATING: u16 = 0x08;
const SHAPE: u16 = 0xF004;
/// Описание рисунка в строке: размер и вид «фигура».
const HEAD: u16 = 0x44;
const KIND: u16 = 0x64;
/// Группа свойств фигуры и её место за текстом.
const GROUP_FLAGS: u16 = 959;
const BEHIND: u32 = 5;
/// Самый большой рисунок до растяжения.
const MAX_SIDE: i64 = 31_680;

/// Рисунки одной части документа: основной или колонтитулов.
#[derive(Debug, Default)]
pub struct Sheet {
    root: Option<u32>,
    shapes: Vec<u8>,
    places: Vec<u32>,
    spots: Vec<u8>,
}

fn drawn(own: &Picture, number: u32) -> Drawn {
    let [left, top, right, bottom] = own.crop.map(|side| side * 100);
    let crop = Crop {
        left,
        top,
        right,
        bottom,
    };
    let mut output = Drawn::picture(number, crop);
    output.name("", &own.description);
    output
}

/// Рисунок в строке целиком.
fn inline(own: &Picture) -> Option<Vec<u8>> {
    let mut blips = Blips::default();
    let number = blips.add(&own.data)?;
    let mut shape = Vec::new();
    drawn(own, number).put(1025, 0, &mut shape);
    // Места на странице у рисунка в строке нет.
    put(&mut shape, (0, 0, ANCHOR), &0x8000_0000_u32.to_le_bytes());
    let mut body = container(SHAPE, 0, &shape);
    body.put(&blips.single(number)?);
    let mut output = Vec::new();
    output.put_u32(u32::from(HEAD) + body.len() as u32);
    output.put_u16(HEAD);
    output.put_u16(KIND);
    output.put(&[0; 20]);
    // Размер до обрезки и растяжение в тысячных долях.
    let (mut goals, mut shares) = (Vec::new(), Vec::new());
    for (axis, side) in [own.width, own.height].into_iter().enumerate() {
        let kept = 1000 - own.crop[axis] - own.crop[axis + 2];
        let whole = (i64::from(side) * 1000 / i64::from(kept.max(10))).max(1);
        let goal = whole.min(MAX_SIDE);
        goals.put_u16(goal as u16);
        shares.put_u16((whole * 1000 / goal).min(0xFFFF) as u16);
    }
    output.put(&goals);
    output.put(&shares);
    output.resize(usize::from(HEAD), 0);
    output.put(&body);
    Some(output)
}

impl Writer<'_> {
    pub fn picture(&mut self, own: &Picture) {
        if let Place::Floating { left, top, wrap } = own.place {
            if matches!(self.part, Part::Main | Part::Headers) {
                return self.floating(own, (left, top), wrap);
            }
            self.losses.add(Loss::Placement);
        }
        let Some(data) = inline(own) else {
            return self.losses.add(Loss::Picture);
        };
        let place = self.data.len() as u32;
        self.data.put(&data);
        self.special(INLINE, &TextLook::default(), Some(place));
    }

    fn floating(&mut self, own: &Picture, (left, top): (i32, i32), wrap: Wrap) {
        let Some(number) = self.blips.add(&own.data) else {
            return self.losses.add(Loss::Picture);
        };
        let index = usize::from(self.part == Part::Headers);
        self.root(index);
        let id = self.numbers.next(index as u16 + 1);
        let mut drawn = drawn(own, number);
        if wrap == Wrap::Behind {
            drawn.table.flag(GROUP_FLAGS, BEHIND, true);
        }
        let mut shape = Vec::new();
        drawn.put(id, 0, &mut shape);
        let sheet = &mut self.sheets[index];
        let spot = sheet.places.len() as u32;
        put(&mut shape, (0, 0, ANCHOR), &spot.to_le_bytes());
        put(&mut shape, (0, 0, DATA), &1_u32.to_le_bytes());
        sheet.shapes.put(&container(SHAPE, 0, &shape));
        sheet.places.push(self.text.at() - self.start);
        sheet.spots.put_u32(id);
        let (width, height) = (size(own.width), size(own.height));
        for side in [
            left,
            top,
            left.saturating_add(i32::from(width)),
            top.saturating_add(i32::from(height)),
        ] {
            sheet.spots.put_i32(side);
        }
        let (kind, is_behind) = match wrap {
            Wrap::Around => (2, 0),
            Wrap::Above => (1, 0),
            Wrap::Front => (3, 0),
            Wrap::Behind => (3, 1),
        };
        // Отступы считаются от поля страницы и от начала абзаца.
        sheet.spots.put_u16(2 << 3 | kind << 5 | is_behind << 14);
        sheet.spots.put_u32(0);
        self.special(FLOATING, &TextLook::default(), None);
    }

    fn root(&mut self, index: usize) -> u32 {
        let known = &mut self.sheets[index].root;
        *known.get_or_insert_with(|| self.numbers.next(index as u16 + 1))
    }

    /// Перечни мест и описание всех рисунков. Сами картинки дописываются в
    /// поток текста.
    pub fn drawings(&mut self, stream: &mut Vec<u8>) {
        if self.numbers.is_empty() {
            return;
        }
        // Рисунок основного текста стоит первым, даже если он пуст.
        let main = self.root(0);
        let list = self.blips.apart(stream);
        let mut data = picture_group(&self.numbers, &self.blips, &list);
        let parts = [
            (Part::Main, place::SHAPES),
            (Part::Headers, place::HEADER_SHAPES),
        ];
        for (index, (part, table)) in parts.into_iter().enumerate() {
            let sheet = &self.sheets[index];
            if index > 0 && sheet.root.is_none() {
                continue;
            }
            data.put_u8(index as u8);
            data.put(&drawing(
                &self.numbers,
                index as u16 + 1,
                sheet.root.unwrap_or(main),
                &sheet.shapes,
                &[],
            ));
            if !sheet.places.is_empty() {
                let end = self.counts[part as usize];
                let mut spots = plc(sheet.places.iter().copied().chain([end]));
                spots.put(&sheet.spots);
                self.directory.put(table, &spots);
            }
        }
        self.directory.put(place::DRAWINGS, &data);
    }
}
