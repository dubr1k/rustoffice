//! Разделы: страница, колонки и вид начала.

use ro_codecs::bytes::Bytes;
use ro_manuscript::{PageSetup, Section, Start};

use crate::plc::Plc;
use crate::prl::Prls;

/// Раздел и номер знака, на котором он кончается.
pub(super) fn read(list: &[u8], stream: &[u8]) -> Vec<(u32, Section)> {
    let plc = Plc::new(list, 12);
    let mut output = Vec::new();
    for index in 0..plc.len() {
        let mut section = Section {
            page: PageSetup::LETTER,
            columns: 1,
            gap: 720,
            ..Section::default()
        };
        let mut input = plc.data(index);
        let place = input.skip(2).and_then(|()| input.u32());
        let data = place.filter(|place| *place != u32::MAX).and_then(|place| {
            let mut input = Bytes::new(stream.get(place as usize..)?);
            let size = usize::from(input.u16()?);
            input.take(size)
        });
        let mut number = None;
        let mut restarts = false;
        for (id, value) in Prls::new(data.unwrap_or_default()) {
            let _ = one(id, value, &mut section, &mut number, &mut restarts);
        }
        section.number_from = number.or(Some(1)).filter(|_| restarts);
        output.push((plc.places[index + 1], section));
    }
    output
}

fn one(
    id: u16,
    mut value: Bytes,
    section: &mut Section,
    number: &mut Option<u32>,
    restarts: &mut bool,
) -> Option<()> {
    let page = &mut section.page;
    match id {
        0x3009 => {
            section.start = match value.u8()? {
                0 | 1 => Start::Continuous,
                3 => Start::EvenPage,
                4 => Start::OddPage,
                _ => Start::NextPage,
            };
        }
        0x300A => section.has_first = value.u8()? != 0,
        0x500B => section.columns = u32::from(value.u16()?.min(43)) + 1,
        0x900C => section.gap = i32::from(value.i16()?).max(0),
        0x3011 => *restarts = value.u8()? != 0,
        0x501C => *number = Some(u32::from(value.u16()?)),
        0x7044 => *number = Some(value.u32()?),
        0xB017 => page.header = i32::from(value.u16()?),
        0xB018 => page.footer = i32::from(value.u16()?),
        0x301D => page.is_landscape = value.u8()? == 2,
        0xB01F => page.width = i32::from(value.u16()?).max(144),
        0xB020 => page.height = i32::from(value.u16()?).max(144),
        0xB021 => page.left = i32::from(value.u16()?),
        0xB022 => page.right = i32::from(value.u16()?),
        0x9023 => page.top = i32::from(value.i16()?),
        0x9024 => page.bottom = i32::from(value.i16()?),
        0xB025 => page.gutter = i32::from(value.u16()?),
        _ => {}
    }
    Some(())
}
