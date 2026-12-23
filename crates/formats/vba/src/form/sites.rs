//! Поток `f`: свойства владельца и места вложенных элементов.

use ro_codecs::bytes::Bytes;
use ro_compound::Storage;
use ro_macros::{Control, ControlKind, Placement};

use super::block::Block;
use super::{control, look};

/// Глубже рамки в рамках не вкладывают.
const MAX_DEPTH: usize = 16;
/// Элементов на одном владельце.
const MAX_CONTROLS: u32 = 4096;
/// Размер владельца, если он не записан.
const SIZE: [i32; 2] = [4000, 3000];

/// Форма, рамка, страница или набор страниц.
#[derive(Default)]
pub struct Owner {
    pub caption: String,
    pub size: [f64; 2],
    pub background: Option<[u8; 3]>,
    pub controls: Vec<Control>,
    pub is_damaged: bool,
}

/// Место элемента: имя, положение и где лежат его свойства.
struct Site {
    control: Control,
    id: i32,
    /// Размер в общем потоке. У владельцев своя папка.
    stored: Option<usize>,
}

/// Непрочитанный список мест.
struct Places<'a> {
    data: &'a [u8],
    /// Впереди описания элементов чужих библиотек.
    has_classes: bool,
}

pub fn read(storage: &Storage, depth: usize) -> Option<Owner> {
    if depth > MAX_DEPTH {
        return None;
    }
    let data = storage.stream("f")?;
    let (mut owner, rest) = owner(data)?;
    let Some((sites, is_whole)) = rest.and_then(sites) else {
        owner.is_damaged = true;
        return Some(owner);
    };
    owner.is_damaged = !is_whole;
    let mut objects: &[u8] = storage.stream("o").map_or(&[], |own| own);
    for site in sites {
        let mut own = site.control;
        let is_read = match site.stored {
            Some(size) => {
                let (data, rest) = objects.split_at(size.min(objects.len()));
                objects = rest;
                control::fill(&mut own, data).is_some()
            }
            None => nested(&mut own, storage, site.id, depth),
        };
        // Имя и место известны, поэтому элемент остаётся в списке.
        owner.is_damaged |= !is_read && own.kind != ControlKind::Unknown;
        owner.controls.push(own);
    }
    Some(owner)
}

/// Элемент, у которого есть свои вложенные.
fn nested(own: &mut Control, storage: &Storage, id: i32, depth: usize) -> bool {
    let Some(inner) = storage.storage(&format!("i{id:02}")) else {
        return false;
    };
    let Some(owner) = read(inner, depth + 1) else {
        return false;
    };
    own.caption = owner.caption;
    own.background = owner.background;
    [own.placement.width, own.placement.height] = owner.size;
    own.children = owner.controls;
    if own.kind == ControlKind::MultiPage {
        pages(own);
    }
    !owner.is_damaged
}

/// Подписи страниц хранит спрятанный набор вкладок.
fn pages(own: &mut Control) {
    let children = std::mem::take(&mut own.children);
    let (strips, mut pages): (Vec<Control>, Vec<Control>) = children
        .into_iter()
        .partition(|child| child.kind == ControlKind::TabStrip);
    let titles = strips.into_iter().flat_map(|strip| strip.tabs);
    for (page, title) in pages.iter_mut().zip(titles) {
        page.kind = ControlKind::Page;
        page.caption = title;
    }
    own.children = pages;
}

/// Свойства владельца и остаток со списком мест, если он дочитан до него.
fn owner(data: &[u8]) -> Option<(Owner, Option<Places<'_>>)> {
    let (mut block, rest) = Block::open(data, false)?;
    let background = block.u32(1)?;
    block.skip(&[2, 3])?;
    let flags = block.u32(6)?.unwrap_or(4);
    for bit in [7, 8, 9] {
        block.u8(bit)?;
    }
    block.u32(13)?;
    block.u16(15)?;
    block.u8(16)?;
    block.u8(17)?;
    block.u32(18)?;
    let caption = block.size(19)?;
    block.u16(20)?;
    block.u16(21)?;
    block.u32(22)?;
    block.u8(23)?;
    block.u8(25)?;
    block.skip(&[26, 27])?;
    block.align();
    let size = block.pair(10)?;
    block.pair(11)?;
    block.pair(12)?;
    let owner = Owner {
        caption: block.text(caption)?,
        size: size.unwrap_or(SIZE).map(look::points),
        background: background.and_then(look::color),
        ..Owner::default()
    };
    // Указатель мыши, шрифт и рисунок владельца.
    let skip = || {
        let mut rest = rest;
        if block.has(15) {
            rest = look::skip_picture(rest)?;
        }
        if block.has(20) {
            rest = look::skip_font(rest)?;
        }
        if block.has(21) {
            rest = look::skip_picture(rest)?;
        }
        Some(rest)
    };
    let has_classes = flags & 0x8000 == 0;
    let places = skip().map(|data| Places { data, has_classes });
    Some((owner, places))
}

/// Места элементов. Второе значение — все ли прочитаны.
fn sites(places: Places) -> Option<(Vec<Site>, bool)> {
    let mut input = Bytes::new(places.data);
    if places.has_classes {
        for _ in 0..input.u16()? {
            input.skip(2)?;
            let size = usize::from(input.u16()?);
            input.skip(size)?;
        }
    }
    let count = input.u32()?;
    if count > MAX_CONTROLS {
        return None;
    }
    input.skip(4)?;
    // Глубина и вид мест: у всех известных элементов он один.
    let start = input.len();
    let mut described = 0;
    while described < count {
        input.skip(1)?;
        let kind = input.u8()?;
        if kind & 0x80 == 0 {
            described += 1;
        } else {
            input.skip(1)?;
            described += u32::from(kind & 0x7F).max(1);
        }
    }
    let size = start - input.len();
    input.skip(size.next_multiple_of(4) - size)?;
    let mut rest = input.rest();
    let mut output = Vec::new();
    for _ in 0..count {
        let Some((site, next)) = site(rest) else {
            return Some((output, false));
        };
        output.push(site);
        rest = next;
    }
    Some((output, true))
}

fn site(data: &[u8]) -> Option<(Site, &[u8])> {
    let (mut block, rest) = Block::open(data, false)?;
    let name = block.size(0)?;
    let tag = block.size(1)?;
    let id = block.u32(2)?.unwrap_or_default().cast_signed();
    block.u32(3)?;
    let flags = block.u32(4)?.unwrap_or(0x33);
    let stored = block.u32(5)?.unwrap_or_default() as usize;
    let tab_index = block.u16(6)?.map_or(-1, u16::cast_signed);
    let class = block.u16(7)?.unwrap_or(0x7FFF);
    block.u16(9)?;
    let tip = block.size(11)?;
    let license = block.size(12)?;
    let source = block.size(13)?;
    let rows = block.size(14)?;
    block.align();
    let name = block.text(name)?;
    let tag = block.text(tag)?;
    let place = block.pair(8)?.unwrap_or_default();
    let tip = block.text(tip)?;
    block.text(license)?;
    let control = Control {
        name,
        kind: kind(class),
        tag,
        tip,
        source: block.text(source)?,
        rows: block.text(rows)?,
        placement: Placement {
            left: look::points(place[0]),
            top: look::points(place[1]),
            ..Placement::default()
        },
        tab_index,
        is_visible: flags & 2 != 0,
        is_default: flags & 4 != 0,
        is_cancel: flags & 8 != 0,
        ..Control::default()
    };
    let site = Site {
        control,
        id,
        stored: (flags & 0x10 != 0).then_some(stored),
    };
    Some((site, rest))
}

/// Вид элемента по номеру в таблице известных.
fn kind(class: u16) -> ControlKind {
    match class {
        7 => ControlKind::Page,
        12 => ControlKind::Image,
        14 => ControlKind::Frame,
        16 => ControlKind::SpinButton,
        17 => ControlKind::CommandButton,
        18 => ControlKind::TabStrip,
        21 => ControlKind::Label,
        // Точный вид общего элемента уточнят его свойства.
        15 | 23 => ControlKind::TextBox,
        24 => ControlKind::ListBox,
        25 => ControlKind::ComboBox,
        26 => ControlKind::CheckBox,
        27 => ControlKind::OptionButton,
        28 => ControlKind::ToggleButton,
        47 => ControlKind::ScrollBar,
        57 => ControlKind::MultiPage,
        _ => ControlKind::Unknown,
    }
}
