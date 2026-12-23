//! Рисунки в строке и поверх текста, текст надписей.

use ro_codecs::bytes::Bytes;
use ro_codecs::raster;
use ro_manuscript::{Block, Flow, Paragraph, Picture, Piece, Place, TextLook};
use ro_odraw::{Blip, Records, Shape, Store, id, shapes};

use super::Reader;
use crate::fib::{Part, place};
use crate::lost::Loss;
use crate::plc::Plc;

/// Вид описания: метафайл, фигура и фигура с именем файла.
const METAFILE: i16 = 0x08;
const NAMED: i16 = 0x66;
/// Надписи внутри групп глубже этого не читаются.
const MAX_DEPTH: usize = 16;

impl Reader<'_> {
    /// Рисунок в строке. `place` — его место в потоке данных.
    pub(super) fn inline(&mut self, place: u32, flow: &mut Flow) {
        match inline(self.data, place) {
            Some(picture) => flow.line.piece(Piece::Picture(picture)),
            None => self.lost.add(Loss::Picture),
        }
    }

    /// Фигура, привязанная к знаку: рисунок или надпись.
    pub(super) fn floating(&mut self, at: u32, flow: &mut Flow) {
        let Some((spot, shape)) = self.drawings.take(at) else {
            return;
        };
        let is_header = at >= self.part(Part::Headers).0;
        let section = self.sections.iter().find(|(end, _)| at < *end || is_header);
        let page = section.map(|(_, section)| section.page).unwrap_or_default();
        let place = spot.place((page.left, page.top));
        let mut found = Found::default();
        self.collect(&shape, is_header, 0, &mut found);
        let is_single = found.pictures.len() == 1 && !shape.is_group();
        for mut picture in found.pictures {
            if is_single {
                (picture.width, picture.height) = spot.size();
                picture.place = place;
            } else {
                // Рисунки группы встают в строку: их взаимное место потеряно.
                self.lost.add(Loss::Shape);
            }
            flow.line.piece(Piece::Picture(picture));
        }
        if !found.blocks.is_empty() {
            self.lost.add(Loss::TextBox);
            flow.aside.extend(found.blocks);
        }
    }

    fn collect(&mut self, shape: &Shape, is_header: bool, depth: usize, found: &mut Found) {
        if depth > MAX_DEPTH {
            return;
        }
        for child in &shape.children {
            self.collect(child, is_header, depth + 1, found);
        }
        if shape.is_group() {
            return;
        }
        let number = shape.properties.number(id::PICTURE).filter(|own| *own > 0);
        let art = shape.properties.text(id::ART_TEXT);
        if let Some(number) = number {
            let picture = self.drawings.store.get(number).cloned();
            match picture.and_then(|blip| picture_of(blip, shape, [2880, 2880])) {
                Some(picture) => found.pictures.push(picture),
                None => self.lost.add(Loss::Picture),
            }
        } else if let Some(record) = &shape.text {
            let index = record.input().u32().unwrap_or_default() >> 16;
            let blocks = self.text_box(index as usize, is_header);
            found.blocks.extend(blocks);
        } else if let Some(text) = art.filter(|text| !text.is_empty()) {
            self.lost.add(Loss::Shape);
            let mut paragraph = Paragraph::default();
            paragraph.push(&text.replace('\r', "\n"), &TextLook::default());
            found.blocks.push(Block::Paragraph(paragraph));
        } else {
            self.lost.add(Loss::Shape);
        }
    }

    /// Текст надписи по номеру с единицы.
    fn text_box(&mut self, number: usize, is_header: bool) -> Vec<Block> {
        let (part, index) = if is_header {
            (Part::HeaderBoxes, place::HEADER_BOXES)
        } else {
            (Part::Boxes, place::BOXES)
        };
        let texts = Plc::new(self.slice(index), 22);
        let Some(index) = number.checked_sub(1) else {
            return Vec::new();
        };
        match texts.range(index) {
            Some(range) if self.drawings.is_new_box(is_header, index) => {
                let mut blocks = self.story(self.within(part, range), None);
                // Последний абзац надписи пустой, если он один — текста нет.
                if let Some(Block::Paragraph(last)) = blocks.last()
                    && last.is_empty()
                {
                    blocks.pop();
                }
                blocks
            }
            _ => Vec::new(),
        }
    }
}

/// Что нашлось внутри фигуры.
#[derive(Default)]
struct Found {
    pictures: Vec<Picture>,
    blocks: Vec<Block>,
}

fn inline(data: &[u8], place: u32) -> Option<Picture> {
    let mut input = Bytes::new(data.get(place as usize..)?);
    let size = input.u32()? as usize;
    let head = usize::from(input.u16()?);
    let mut own = Bytes::new(input.take(head.checked_sub(6)?)?);
    let mut input = Bytes::new(input.take(size.checked_sub(head)?.min(input.len()))?);
    let kind = own.i16()?;
    own.skip(20)?;
    let mut number = || own.u16().map(i32::from);
    let (width, height) = (number()?, number()?);
    let (across, down) = (number()?, number()?);
    // Доли записаны в тысячных, ноль значит «без изменений».
    let scaled = |side: i32, share: i32| match share {
        0 => side,
        share => side.saturating_mul(share) / 1000,
    };
    let size = [scaled(width, across), scaled(height, down)];
    if kind == METAFILE {
        let data = raster::placeable(input.rest(), width.max(1), height.max(1));
        return picture_of(
            Blip {
                data,
                extension: "wmf",
            },
            &Shape::default(),
            size,
        );
    }
    if kind == NAMED {
        let name = usize::from(input.u8()?);
        input.skip(name)?;
    }
    let data = input.rest();
    let mut records = Records::new(data);
    records.next()?;
    let (first, rest) = data.split_at(records.position().min(data.len()));
    let shape = shapes(first).into_iter().next().unwrap_or_default();
    let store = Store::loose(rest);
    let number = shape.properties.number(id::PICTURE).unwrap_or(1);
    let blip = store.get(number).or_else(|| store.get(1))?.clone();
    picture_of(blip, &shape, size)
}

/// Рисунок указанного размера за вычетом обрезанного.
fn picture_of(blip: Blip, shape: &Shape, size: [i32; 2]) -> Option<Picture> {
    let cut = shape.crop();
    let crop =
        [cut.left, cut.top, cut.right, cut.bottom].map(|side| (side / 100).clamp(-1000, 990));
    let side = |axis: usize| {
        let whole = if size[axis] > 0 { size[axis] } else { 1440 };
        let kept = (1000 - crop[axis] - crop[axis + 2]).max(10);
        (i64::from(whole) * i64::from(kept) / 1000).clamp(1, 31_680) as i32
    };
    Some(Picture {
        extension: Picture::sniff(&blip.data)?,
        width: side(0),
        height: side(1),
        data: blip.data.into(),
        crop,
        description: shape.properties.text(id::DESCRIPTION).unwrap_or_default(),
        place: Place::Inline,
    })
}
