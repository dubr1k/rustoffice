//! Оформление ячеек и числовые форматы.

use std::collections::HashMap;

use ro_codecs::bytes::Put;
use ro_ledger::{Align, Edge, Look, VerticalAlign};
use ro_sheets::BorderLine;

use super::colors::{Colors, full};
use super::fonts::Fonts;
use super::loss::{Loss, Losses};
use super::stream::Stream;
use super::text;
use crate::{ids, look};

/// Оформлений стилей в начале каждой книги. Следующее — обычное у ячеек.
const STYLES: usize = 15;
const MAX_LOOKS: usize = 4050;
/// Первый номер собственного формата и сколько их бывает.
const FIRST_CODE: u16 = 164;
const MAX_CODES: usize = 200;
/// Цвета, которые выбирает программа: линия, фон узора и сам узор.
const AUTOMATIC_LINE: u32 = 0x40;
const AUTOMATIC_FRONT: u16 = 0x40;
const AUTOMATIC_BACK: u16 = 0x41;

/// Форматы, которые Excel показывает по языку системы, лежат в файле всегда.
const LOCAL: [(u16, &str); 8] = [
    (5, "\"$\"#,##0_);\\(\"$\"#,##0\\)"),
    (6, "\"$\"#,##0_);[Red]\\(\"$\"#,##0\\)"),
    (7, "\"$\"#,##0.00_);\\(\"$\"#,##0.00\\)"),
    (8, "\"$\"#,##0.00_);[Red]\\(\"$\"#,##0.00\\)"),
    (
        42,
        "_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)",
    ),
    (41, "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)"),
    (
        44,
        "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)",
    ),
    (43, "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)"),
];

/// Номер оформления в файле по номеру общей модели.
pub fn place(index: usize) -> u16 {
    let place = STYLES + index;
    if place < MAX_LOOKS {
        place as u16
    } else {
        STYLES as u16
    }
}

#[derive(Default)]
pub struct Codes {
    list: Vec<String>,
    known: HashMap<String, u16>,
}

impl Codes {
    pub fn index(&mut self, code: &str, losses: &mut Losses) -> u16 {
        // Номера от 37 до 44 читаются по-разному в разных странах.
        let builtin = ro_xlsx::BUILTIN_FORMATS.iter();
        let builtin = builtin.filter(|(id, _)| !(37..=44).contains(id));
        if let Some((id, _)) = builtin.into_iter().find(|(_, own)| *own == code) {
            return *id as u16;
        }
        if let Some(index) = self.known.get(code) {
            return *index;
        }
        if self.list.len() >= MAX_CODES || code.encode_utf16().count() > 255 {
            losses.add(Loss::Look);
            return 0;
        }
        let index = FIRST_CODE + self.list.len() as u16;
        self.list.push(code.to_owned());
        self.known.insert(code.to_owned(), index);
        index
    }

    pub fn put(&self, output: &mut Stream) {
        let own = (FIRST_CODE..).zip(self.list.iter().map(String::as_str));
        for (id, code) in LOCAL.into_iter().chain(own) {
            let mut data = Vec::new();
            data.put_u16(id);
            text::long(code, 255, &mut data);
            output.put(ids::FORMAT, &data);
        }
    }
}

/// Номер линии границы.
pub fn line(own: BorderLine) -> u32 {
    let place = look::LINES.iter().position(|line| *line == own);
    place.map_or(1, |place| place as u32 + 1)
}

/// Свойство расширения: номер и данные.
type Extension = Vec<(u16, Vec<u8>)>;

/// Номер цвета, а если он неточный — и сам цвет в расширении.
fn color(value: [u8; 3], kind: u16, colors: &mut Colors, extension: &mut Extension) -> u16 {
    let index = colors.index(value);
    if !colors.is_exact(index, value) {
        let mut data = Vec::new();
        full(value, &mut data);
        extension.push((kind, data));
    }
    index
}

fn edge(own: Option<Edge>, kind: u16, colors: &mut Colors, extension: &mut Extension) -> [u32; 2] {
    let Some(own) = own else {
        return [0, 0];
    };
    let color = own.color.map_or(AUTOMATIC_LINE, |value| {
        u32::from(color(value, kind, colors, extension))
    });
    [line(own.line), color]
}

fn align(look: &Look) -> u8 {
    let across = match look.horizontal {
        Align::General => 0,
        Align::Left => 1,
        Align::Center => 2,
        Align::Right => 3,
        Align::Fill => 4,
        Align::Justify => 5,
        Align::Across => 6,
        Align::Distributed => 7,
    };
    let down = match look.vertical {
        VerticalAlign::Top => 0,
        VerticalAlign::Center => 1,
        VerticalAlign::Bottom => 2,
        VerticalAlign::Justify => 3,
        VerticalAlign::Distributed => 4,
    };
    across | u8::from(look.wrap) << 3 | down << 4
}

/// Чем оформление стиля отличается от оформления ячейки.
struct Style {
    font: u16,
    code: u16,
    flags: u16,
    /// Какие свойства ячейка не берёт у стиля.
    own: u8,
}

fn data(look: &Look, style: &Style, colors: &mut Colors) -> (Vec<u8>, Extension) {
    let mut extension = Extension::new();
    let [left, right, top, bottom] = look.edges.sides;
    let left = edge(left, 0x09, colors, &mut extension);
    let right = edge(right, 0x0A, colors, &mut extension);
    let top = edge(top, 0x07, colors, &mut extension);
    let bottom = edge(bottom, 0x08, colors, &mut extension);
    let has_diagonal = look.edges.rises || look.edges.falls;
    let diagonal = look.edges.diagonal.filter(|_| has_diagonal);
    let diagonal = edge(diagonal, 0x0B, colors, &mut extension);
    if let Some(value) = look.font.color {
        color(value, 0x0D, colors, &mut extension);
    }
    let front = look
        .fill
        .map(|value| color(value, 0x04, colors, &mut extension));
    if look.indent > 15 {
        let indent = u16::from(look.indent).min(250);
        extension.push((0x0F, indent.to_le_bytes().to_vec()));
    }
    let turn = match look.rotation {
        Look::STACKED => 0xFF,
        turn if turn < 0 => (90 - turn).min(180) as u8,
        turn => turn.min(90) as u8,
    };
    let mut output = Vec::new();
    output.put_u16(style.font);
    output.put_u16(style.code);
    let locks = u16::from(look.is_locked) | u16::from(look.hides_formula) << 1;
    output.put_u16(style.flags | locks);
    let indent = look.indent.min(15) | u8::from(look.shrinks) << 4;
    output.put(&[align(look), turn, indent, style.own]);
    let has_down = diagonal[0] != 0 && look.edges.falls;
    let has_up = diagonal[0] != 0 && look.edges.rises;
    output.put_u32(
        left[0]
            | right[0] << 4
            | top[0] << 8
            | bottom[0] << 12
            | left[1] << 16
            | right[1] << 23
            | u32::from(has_down) << 30
            | u32::from(has_up) << 31,
    );
    output.put_u32(
        top[1]
            | bottom[1] << 7
            | diagonal[1] << 14
            | diagonal[0] << 21
            | u32::from(!extension.is_empty()) << 25
            | u32::from(front.is_some()) << 26,
    );
    output.put_u16(front.unwrap_or(AUTOMATIC_FRONT) | AUTOMATIC_BACK << 7);
    (output, extension)
}

/// Контрольная сумма: по ней Excel узнаёт, что расширения относятся к этим
/// оформлениям.
fn checksum(data: &[u8]) -> u32 {
    data.iter().fold(0_u32, |sum, byte| {
        let mut value = (sum >> 24 ^ u32::from(*byte)) << 24;
        for _ in 0..8 {
            let has_top = value >> 31 != 0;
            value <<= 1;
            if has_top {
                value ^= 0xAF;
            }
        }
        sum << 8 ^ value
    })
}

/// Записывает все оформления и расширения с точными цветами.
pub fn put(
    looks: &[Look],
    fonts: &mut Fonts,
    codes: &mut Codes,
    colors: &mut Colors,
    losses: &mut Losses,
) -> Stream {
    let usual = looks.first().cloned().unwrap_or_default();
    let mut all = Vec::new();
    for index in 0..STYLES {
        let style = Style {
            font: 0,
            code: 0,
            // Стиль без родителя. У служебных стилей свои только шрифты.
            flags: 0xFFF4,
            own: if index == 0 { 0 } else { 0xF4 },
        };
        let own = Look {
            font: usual.font.clone(),
            ..Look::default()
        };
        all.push(data(&own, &style, colors));
    }
    if looks.len() > MAX_LOOKS - STYLES {
        losses.add(Loss::Look);
    }
    for look in looks.iter().take(MAX_LOOKS - STYLES) {
        let font = fonts.index(&look.font).unwrap_or_else(|| {
            losses.add(Loss::Look);
            0
        });
        let style = Style {
            font,
            code: codes.index(&look.number, losses),
            flags: 0,
            own: 0xFC,
        };
        all.push(data(look, &style, colors));
    }
    let mut output = Stream::default();
    for (data, _) in &all {
        output.put(ids::XF, data);
    }
    if all.iter().any(|(_, extension)| !extension.is_empty()) {
        let every: Vec<u8> = all.iter().flat_map(|(data, _)| data).copied().collect();
        let mut data = future(ids::XF_CHECKSUM);
        data.put_u16(0);
        data.put_u16(all.len() as u16);
        data.put_u32(checksum(&every));
        output.put(ids::XF_CHECKSUM, &data);
        for (index, (_, extension)) in all.iter().enumerate() {
            let mut data = future(ids::XF_EXT);
            data.put_u16(0);
            data.put_u16(index as u16);
            properties(extension, &mut data);
            output.put(ids::XF_EXT, &data);
        }
    }
    output
}

/// Запас и список свойств расширения.
fn properties(extension: &Extension, output: &mut Vec<u8>) {
    output.put_u16(0);
    output.put_u16(extension.len() as u16);
    for (kind, own) in extension {
        output.put_u16(*kind);
        output.put_u16(own.len() as u16 + 4);
        output.put(own);
    }
}

/// Заголовок записи, которой не было в Excel 97.
pub fn future(id: u16) -> Vec<u8> {
    let mut data = vec![0; 12];
    data[..2].copy_from_slice(&id.to_le_bytes());
    data
}
