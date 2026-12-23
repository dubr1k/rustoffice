//! Текст ячейки: сплошной или из кусков со своими шрифтами.

use ro_codecs::bytes::{Bytes, Put};
use ro_xlsx::text::{decode, encode};

use crate::font::Font;
use crate::record::{Fields, PutFields};
use crate::styles::Styles;
use crate::xml::{Element, Tag, close, space};

const KINDS: [&str; 4] = [
    "halfwidthKatakana",
    "fullwidthKatakana",
    "Hiragana",
    "noConversion",
];
const ALIGNMENTS: [&str; 4] = ["noControl", "left", "center", "distributed"];

fn slice(units: &[u16], start: usize, end: usize) -> String {
    let end = end.min(units.len());
    String::from_utf16_lossy(units.get(start.min(end)..end).unwrap_or_default())
}

fn put_text(text: &str, output: &mut String) {
    let encoded = encode(text);
    output.push_str(&format!("<t{}>{encoded}</t>", space(text)));
}

/// Содержимое тегов `si`, `is` и `text`.
pub fn read(mut input: Bytes, fonts: &[Font]) -> Option<String> {
    let flags = input.u8()?;
    let text = input.string()?;
    let mut output = String::new();
    let mut runs = Vec::new();
    if flags & 1 != 0 {
        for _ in 0..input.u32()? {
            runs.push((usize::from(input.u16()?), usize::from(input.u16()?)));
        }
    }
    if runs.is_empty() {
        put_text(&text, &mut output);
    } else {
        let units: Vec<u16> = text.encode_utf16().collect();
        if runs[0].0 > 0 {
            output.push_str("<r>");
            put_text(&slice(&units, 0, runs[0].0), &mut output);
            output.push_str("</r>");
        }
        for (index, (start, font)) in runs.iter().enumerate() {
            let end = runs.get(index + 1).map_or(units.len(), |next| next.0);
            if end <= *start && !units.is_empty() {
                continue;
            }
            output.push_str("<r>");
            if let Some(font) = fonts.get(*font) {
                output.push_str("<rPr>");
                font.write("rFont", &mut output);
                output.push_str("</rPr>");
            }
            put_text(&slice(&units, *start, end), &mut output);
            output.push_str("</r>");
        }
    }
    if flags & 2 != 0 {
        read_phonetic(&mut input, &mut output);
    }
    Some(output)
}

/// Подсказки произношения над иероглифами.
fn read_phonetic(input: &mut Bytes, output: &mut String) -> Option<()> {
    let units: Vec<u16> = input.string()?.encode_utf16().collect();
    let count = input.u32()?;
    let mut runs = Vec::new();
    for _ in 0..count {
        let [start, base, length] = [input.u16()?, input.u16()?, input.u16()?];
        runs.push((start, base, length, input.u16()?, input.u16()?));
    }
    for (index, (start, base, length, ..)) in runs.iter().enumerate() {
        let end = runs
            .get(index + 1)
            .map_or(units.len(), |next| usize::from(next.0));
        Tag::new("rPh")
            .with("sb", base)
            .with("eb", u32::from(*base) + u32::from(*length))
            .open(output);
        put_text(&slice(&units, usize::from(*start), end), output);
        close("rPh", output);
    }
    let (.., font, flags) = runs.first()?;
    Tag::new("phoneticPr")
        .with("fontId", font)
        .with("type", KINDS[usize::from(flags & 3)])
        .with("alignment", ALIGNMENTS[usize::from(flags >> 2 & 3)])
        .empty(output);
    Some(())
}

/// Текст элемента без оформления.
pub fn plain(element: Element) -> String {
    element
        .elements()
        .map(|child| match child.name() {
            "t" => decode(&child.content()).into_owned(),
            "r" => {
                let text = child.child("t").map(Element::content);
                decode(&text.unwrap_or_default()).into_owned()
            }
            _ => String::new(),
        })
        .collect()
}

/// `is_rich` требует кусков даже у сплошного текста: так записаны
/// примечания.
pub fn data(element: Element, styles: &mut Styles, is_rich: bool) -> Vec<u8> {
    let mut text = String::new();
    let mut length = 0_usize;
    let mut runs: Vec<(u16, u16)> = Vec::new();
    for child in element.elements() {
        let part = match child.name() {
            "t" => decode(&child.content()).into_owned(),
            "r" => {
                let font = child.child("rPr").map(|font| styles.font(Font::of(font)));
                // До первого оформленного куска действует шрифт ячейки.
                if let Some(font) = font.or((!runs.is_empty()).then_some(0)) {
                    runs.push((length.min(0xFFFF) as u16, font));
                }
                let part = child.child("t").map(Element::content);
                decode(&part.unwrap_or_default()).into_owned()
            }
            _ => continue,
        };
        length += part.encode_utf16().count();
        text.push_str(&part);
    }
    if is_rich && runs.is_empty() {
        runs.push((0, 0));
    }
    let hints = phonetic(element);
    let mut output = Vec::new();
    output.put_u8(u8::from(!runs.is_empty()) | u8::from(hints.is_some() && !is_rich) << 1);
    output.put_string(&text);
    if !runs.is_empty() {
        output.put_u32(runs.len() as u32);
        for (start, font) in runs {
            output.put_u16(start);
            output.put_u16(font);
        }
    }
    if let Some(hints) = hints.filter(|_| !is_rich) {
        output.put(&hints);
    }
    output
}

fn phonetic(element: Element) -> Option<Vec<u8>> {
    let look = element.child("phoneticPr");
    let font = look.and_then(|look| look.number("fontId")).unwrap_or(0_u16);
    let kind = look
        .and_then(|look| look.choice("type", &KINDS))
        .unwrap_or(1);
    let align = look
        .and_then(|look| look.choice("alignment", &ALIGNMENTS))
        .unwrap_or(1);
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut length = 0_u16;
    for hint in element.all("rPh") {
        let part = hint.child("t").map(Element::content).unwrap_or_default();
        let part = decode(&part).into_owned();
        let start: u16 = hint.number("sb")?;
        let end: u16 = hint.number("eb")?;
        runs.push((length, start, end.checked_sub(start)?));
        length = length.checked_add(part.encode_utf16().count() as u16)?;
        text.push_str(&part);
    }
    if runs.is_empty() {
        return None;
    }
    let mut output = Vec::new();
    output.put_string(&text);
    output.put_u32(runs.len() as u32);
    for (own, start, count) in runs {
        for value in [own, start, count, font, (kind | align << 2) as u16] {
            output.put_u16(value);
        }
    }
    Some(output)
}
