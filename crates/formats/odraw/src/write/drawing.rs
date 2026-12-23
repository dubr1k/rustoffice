//! Номера фигур и обёртки рисунков.

use ro_codecs::bytes::Put;

use super::{Blips, Table, container, put};
use crate::Bounds;
use crate::shape::{ANCHOR_SPACE, DRAWING, GROUP, HEAD, SHAPE};
use crate::store::DGG;

/// Фигур в одном блоке номеров.
const BLOCK: u32 = 1024;
const GROUP_HEAD: u16 = 0xF006;
const DRAWING_HEAD: u16 = 0xF008;
/// Цвета меню, которыми пользовались последними.
const MENU: u16 = 0xF11E;

/// Счёт фигур всех рисунков документа.
#[derive(Debug, Default)]
pub struct Numbers {
    /// Рисунок и число занятых номеров блока.
    blocks: Vec<(u16, u32)>,
}

impl Numbers {
    /// Следующий номер фигуры рисунка. Рисунки считаются с единицы.
    pub fn next(&mut self, drawing: u16) -> u32 {
        let known = self.blocks.iter().rposition(|own| own.0 == drawing);
        let index = match known.filter(|index| self.blocks[*index].1 < BLOCK) {
            Some(index) => index,
            None => {
                self.blocks.push((drawing, 0));
                self.blocks.len() - 1
            }
        };
        let used = &mut self.blocks[index].1;
        *used += 1;
        (index as u32 + 1) * BLOCK + *used - 1
    }

    /// Фигур в документе ещё нет.
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    fn count(&self, drawing: u16) -> u32 {
        let own = self.blocks.iter().filter(|own| own.0 == drawing);
        own.map(|own| own.1).sum()
    }

    fn last(&self, drawing: u16) -> u32 {
        let index = self.blocks.iter().rposition(|own| own.0 == drawing);
        index.map_or(BLOCK, |index| {
            (index as u32 + 1) * BLOCK + self.blocks[index].1 - 1
        })
    }
}

/// Общие сведения о рисунках документа и список картинок.
pub fn picture_group(numbers: &Numbers, blips: &Blips, list: &[u8]) -> Vec<u8> {
    let mut head = Vec::new();
    head.put_u32((numbers.blocks.len() as u32 + 1) * BLOCK + 1);
    head.put_u32(numbers.blocks.len() as u32 + 1);
    head.put_u32(numbers.blocks.iter().map(|own| own.1).sum());
    let mut drawings: Vec<u16> = numbers.blocks.iter().map(|own| own.0).collect();
    drawings.sort_unstable();
    drawings.dedup();
    head.put_u32(drawings.len() as u32);
    for (drawing, used) in &numbers.blocks {
        head.put_u32(u32::from(*drawing));
        head.put_u32(*used);
    }
    let mut data = Vec::new();
    put(&mut data, (0, 0, GROUP_HEAD), &head);
    if !blips.is_empty() {
        data.put(list);
    }
    let mut usual = Table::default();
    usual.set(191, 0x0008_0008);
    usual.set(385, 0x0800_0041);
    usual.set(448, 0x0800_0040);
    usual.put(&mut data);
    let mut menu = Vec::new();
    for color in [0x0800_000D_u32, 0x0800_000C, 0x0800_0017, 0x1000_00F7] {
        menu.put_u32(color);
    }
    put(&mut data, (0, 4, MENU), &menu);
    container(DGG, 0, &data)
}

/// Место внутри группы или её собственные координаты.
pub fn space(kind: u16, version: u8, bounds: &Bounds) -> Vec<u8> {
    let mut data = Vec::new();
    for own in [bounds.left, bounds.top, bounds.right, bounds.bottom] {
        data.put_i32(own);
    }
    let mut output = Vec::new();
    put(&mut output, (version, 0, kind), &data);
    output
}

/// Группа: `head` — записи самой группы после её номера, `children` — готовые
/// фигуры.
pub fn group(id: u32, flags: u32, own: &Bounds, head: &[u8], children: &[u8]) -> Vec<u8> {
    let mut data = space(ANCHOR_SPACE, 1, own);
    let mut number = Vec::new();
    number.put_u32(id);
    number.put_u32(flags | 1);
    put(&mut data, (2, 0, HEAD), &number);
    data.put(head);
    let mut content = container(SHAPE, 0, &data);
    content.put(children);
    container(GROUP, 0, &content)
}

/// Рисунок целиком. `root` — номер его внешней группы, `after` — записи за
/// ней: фон слайда.
pub fn drawing(numbers: &Numbers, own: u16, root: u32, children: &[u8], after: &[u8]) -> Vec<u8> {
    let mut head = Vec::new();
    head.put_u32(numbers.count(own));
    head.put_u32(numbers.last(own));
    let mut data = Vec::new();
    put(&mut data, (0, own, DRAWING_HEAD), &head);
    data.put(&group(root, 4, &Bounds::default(), &[], children));
    data.put(after);
    container(DRAWING, 0, &data)
}
