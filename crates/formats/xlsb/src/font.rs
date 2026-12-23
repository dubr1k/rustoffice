//! Шрифт книги и куска текста.

use ro_codecs::bytes::{Bytes, Put};

use crate::color::Color;
use crate::record::{Fields, PutFields};
use crate::xml::{Element, Tag};

/// Подчёркивание: номер записи и слово SpreadsheetML.
const UNDERLINES: [(u8, &str); 4] = [
    (0x01, "single"),
    (0x02, "double"),
    (0x21, "singleAccounting"),
    (0x22, "doubleAccounting"),
];

/// Свойства шрифта. В условном оформлении заданы не все, поэтому у каждого
/// есть состояние «не указано».
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Font {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: Option<bool>,
    pub condense: Option<bool>,
    pub extend: Option<bool>,
    pub outline: Option<bool>,
    pub shadow: Option<bool>,
    pub underline: Option<u8>,
    pub script: Option<u8>,
    /// Размер в двадцатых долях пункта.
    pub height: Option<u32>,
    pub color: Option<Color>,
    pub name: Option<String>,
    pub family: Option<u8>,
    pub charset: Option<u8>,
    pub scheme: Option<u8>,
}

impl Font {
    pub fn read(mut input: Bytes) -> Option<Self> {
        let height = input.u16()?;
        let flags = input.u16()?;
        let weight = input.u16()?;
        let script = input.u16()?;
        let (underline, family, charset) = (input.u8()?, input.u8()?, input.u8()?);
        input.skip(1)?;
        let color = Color::read(&mut input)?;
        let scheme = input.u8()?;
        let name = input.string()?;
        let on = |bit: u16| (flags & bit != 0).then_some(true);
        let known = |value: u8| (value != 0).then_some(value);
        Some(Self {
            bold: (weight >= 0x258).then_some(true),
            italic: on(0x02),
            strike: on(0x08),
            condense: on(0x40),
            extend: on(0x80),
            outline: on(0x10),
            shadow: on(0x20),
            underline: known(underline),
            script: known(script as u8),
            height: Some(u32::from(height)),
            color,
            name: Some(name),
            family: known(family),
            charset: known(charset),
            scheme: known(scheme),
        })
    }

    /// Запись шрифта книги. Чего нет, то получает обычное значение.
    pub fn data(&self) -> Vec<u8> {
        let mut output = Vec::new();
        let height = self.height.unwrap_or(220).clamp(20, 8191);
        output.put_u16(height as u16);
        let flag = |value: Option<bool>, bit: u16| {
            if value == Some(true) { bit } else { 0 }
        };
        output.put_u16(
            flag(self.italic, 0x02)
                | flag(self.strike, 0x08)
                | flag(self.outline, 0x10)
                | flag(self.shadow, 0x20)
                | flag(self.condense, 0x40)
                | flag(self.extend, 0x80),
        );
        output.put_u16(if self.bold == Some(true) { 700 } else { 400 });
        output.put_u16(u16::from(self.script.unwrap_or(0)));
        output.put_u8(self.underline.unwrap_or(0));
        output.put_u8(self.family.unwrap_or(0));
        output.put_u8(self.charset.unwrap_or(0));
        output.put_u8(0);
        Color::put(self.color, &mut output);
        output.put_u8(self.scheme.unwrap_or(0));
        output.put_string(self.name.as_deref().unwrap_or("Calibri"));
        output
    }

    /// Содержимое тега шрифта. Имя в тексте ячейки записано другим тегом.
    pub fn write(&self, name: &'static str, output: &mut String) {
        let mut flag = |tag: &'static str, value: Option<bool>| {
            if let Some(value) = value {
                Tag::new(tag).off("val", value).empty(output);
            }
        };
        flag("b", self.bold);
        flag("i", self.italic);
        flag("strike", self.strike);
        flag("condense", self.condense);
        flag("extend", self.extend);
        flag("outline", self.outline);
        flag("shadow", self.shadow);
        if let Some(code) = self.underline {
            let known = UNDERLINES.iter().find(|(own, _)| *own == code);
            let word = known.map_or("none", |(_, word)| word);
            Tag::new("u").with("val", word).empty(output);
        }
        if let Some(script) = self.script {
            let word = match script {
                1 => "superscript",
                2 => "subscript",
                _ => "baseline",
            };
            Tag::new("vertAlign").with("val", word).empty(output);
        }
        if let Some(height) = self.height {
            Tag::new("sz")
                .with("val", crate::xml::number(f64::from(height) / 20.0))
                .empty(output);
        }
        if let Some(color) = self.color {
            color.write("color", output);
        }
        if let Some(own) = &self.name {
            Tag::new(name).text("val", own).empty(output);
        }
        if let Some(family) = self.family {
            Tag::new("family").with("val", family).empty(output);
        }
        if let Some(charset) = self.charset {
            Tag::new("charset").with("val", charset).empty(output);
        }
        if let Some(scheme) = self.scheme {
            let word = match scheme {
                1 => "major",
                2 => "minor",
                _ => "none",
            };
            Tag::new("scheme").with("val", word).empty(output);
        }
    }

    pub fn of(element: Element) -> Self {
        let mut font = Self::default();
        for child in element.elements() {
            let flag = || Some(child.flag("val", true));
            let value = || child.attribute("val").unwrap_or_default();
            match child.name() {
                "b" => font.bold = flag(),
                "i" => font.italic = flag(),
                "strike" => font.strike = flag(),
                "condense" => font.condense = flag(),
                "extend" => font.extend = flag(),
                "outline" => font.outline = flag(),
                "shadow" => font.shadow = flag(),
                "u" => {
                    let value = value();
                    let word = if value.is_empty() { "single" } else { &value };
                    let known = UNDERLINES.iter().find(|(_, own)| *own == word);
                    font.underline = Some(known.map_or(0, |(code, _)| *code));
                }
                "vertAlign" => {
                    font.script = Some(match value().as_ref() {
                        "superscript" => 1,
                        "subscript" => 2,
                        _ => 0,
                    });
                }
                "sz" => {
                    let size: Option<f64> = child.number("val");
                    font.height = size.map(|size| (size * 20.0).round() as u32);
                }
                "color" => font.color = Color::of(child),
                "name" | "rFont" => font.name = Some(value().into_owned()),
                "family" => font.family = child.number("val"),
                "charset" => font.charset = child.number("val"),
                "scheme" => {
                    font.scheme = Some(match value().as_ref() {
                        "major" => 1,
                        "minor" => 2,
                        _ => 0,
                    });
                }
                _ => {}
            }
        }
        font
    }
}
