//! Условное оформление (DXF): набор свойств, заданы из которых не все.

use ro_codecs::bytes::{Bytes, Put};

use crate::color::Color;
use crate::font::Font;
use crate::look::{Alignment, Protection};
use crate::paint::{Border, Fill, Gradient, Line};
use crate::xml::{Element, Tag};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Differential {
    pub font: Font,
    pub fill: Fill,
    pub border: Border,
    /// Номер числового формата и его код.
    pub format: Option<(Option<u16>, Option<String>)>,
    pub alignment: Alignment,
    pub protection: Protection,
}

impl Differential {
    pub fn read(mut input: Bytes) -> Option<Self> {
        input.skip(4)?;
        let mut output = Self::default();
        for _ in 0..input.u16()? {
            let kind = input.u16()?;
            let size = usize::from(input.u16()?).checked_sub(4)?;
            output.property(kind, Bytes::new(input.take(size)?));
        }
        Some(output)
    }

    /// Непонятное свойство пропускается: остальное оформление от него не
    /// зависит.
    fn property(&mut self, kind: u16, mut data: Bytes) -> Option<()> {
        let font = &mut self.font;
        let flag = || data.clone().u8().map(|value| value != 0);
        match kind {
            0x00 => self.fill.pattern = data.u8().map(u32::from),
            0x01 => self.fill.fore = Color::read(&mut data)?,
            0x02 => self.fill.back = Color::read(&mut data)?,
            0x03 => self.fill.gradient = Gradient::read(&mut data),
            0x04 => {
                data.skip(2)?;
                let position = data.f64()?;
                let color = Color::read(&mut data)?;
                let gradient = self.fill.gradient.as_mut()?;
                gradient.stops.push((position, color));
            }
            0x05 => font.color = Color::read(&mut data)?,
            0x06 => self.border.top = line(data),
            0x07 => self.border.bottom = line(data),
            0x08 => self.border.left = line(data),
            0x09 => self.border.right = line(data),
            0x0A => self.border.diagonal = line(data),
            0x0B => self.border.vertical = line(data),
            0x0C => self.border.horizontal = line(data),
            0x0D => self.border.up = flag(),
            0x0E => self.border.down = flag(),
            0x0F => self.alignment.horizontal = data.u8().filter(|value| *value != 0xFF),
            0x10 => self.alignment.vertical = data.u8(),
            0x11 => self.alignment.rotation = data.u8(),
            0x12 => self.alignment.indent = data.u16(),
            0x13 => self.alignment.reading = data.u8(),
            0x14 => self.alignment.wrap = flag(),
            0x15 => self.alignment.last = flag(),
            0x16 => self.alignment.shrink = flag(),
            0x18 => {
                let count = data.u16()?;
                font.name = data.utf16(usize::from(count));
            }
            0x19 => font.bold = Some(data.u16()? >= 0x258),
            0x1A => font.underline = data.u8(),
            0x1B => font.script = data.u8(),
            0x1C => font.italic = flag(),
            0x1D => font.strike = flag(),
            0x1E => font.outline = flag(),
            0x1F => font.shadow = flag(),
            0x20 => font.condense = flag(),
            0x21 => font.extend = flag(),
            0x22 => font.charset = data.u8(),
            0x23 => font.family = data.u8(),
            0x24 => font.height = data.u32(),
            0x25 => font.scheme = data.u8().filter(|value| *value != 0xFF),
            0x26 => {
                let count = data.u16()?;
                let code = data.utf16(usize::from(count))?;
                self.format.get_or_insert_default().1 = Some(code);
            }
            0x29 => self.format.get_or_insert_default().0 = data.u16(),
            0x2A => self.alignment.relative = data.i16().filter(|value| *value != 255),
            0x2B => self.protection.locked = flag(),
            0x2C => self.protection.hidden = flag(),
            _ => {}
        }
        Some(())
    }

    pub fn data(&self) -> Vec<u8> {
        let mut sink = Sink::default();
        self.put_fill(&mut sink);
        let font = &self.font;
        sink.color(0x05, font.color);
        let border = &self.border;
        for (kind, line) in [
            (0x06, border.top),
            (0x07, border.bottom),
            (0x08, border.left),
            (0x09, border.right),
            (0x0A, border.diagonal),
            (0x0B, border.vertical),
            (0x0C, border.horizontal),
        ] {
            if let Some((style, color)) = line {
                let mut data = Vec::new();
                Color::put(color, &mut data);
                data.put_u16(style as u16);
                sink.put(kind, &data);
            }
        }
        sink.flag(0x0D, border.up);
        sink.flag(0x0E, border.down);
        let look = &self.alignment;
        sink.byte(0x0F, look.horizontal);
        sink.byte(0x10, look.vertical);
        sink.byte(0x11, look.rotation);
        sink.short(0x12, look.indent);
        sink.byte(0x13, look.reading);
        sink.flag(0x14, look.wrap);
        sink.flag(0x15, look.last);
        sink.flag(0x16, look.shrink);
        if let Some(name) = &font.name {
            sink.text(0x18, name);
        }
        let weight = font.bold.map(|bold| if bold { 700 } else { 400 });
        sink.short(0x19, weight);
        sink.short(0x1A, font.underline.map(u16::from));
        sink.short(0x1B, font.script.map(u16::from));
        sink.flag(0x1C, font.italic);
        sink.flag(0x1D, font.strike);
        sink.flag(0x1E, font.outline);
        sink.flag(0x1F, font.shadow);
        sink.flag(0x20, font.condense);
        sink.flag(0x21, font.extend);
        sink.byte(0x22, font.charset);
        sink.byte(0x23, font.family);
        if let Some(height) = font.height {
            sink.put(0x24, &height.to_le_bytes());
        }
        sink.byte(0x25, font.scheme);
        if let Some((id, code)) = &self.format {
            if let Some(code) = code {
                sink.text(0x26, code);
            }
            sink.short(0x29, *id);
        }
        sink.short(0x2A, look.relative.map(|value| value as u16));
        sink.flag(0x2B, self.protection.locked);
        sink.flag(0x2C, self.protection.hidden);
        let has_inner = border.vertical.is_some() || border.horizontal.is_some();
        let mut output = Vec::new();
        output.put_u16(if has_inner { 0x8000 } else { 0 });
        output.put_u16(0);
        output.put_u16(sink.count);
        output.put(&sink.data);
        output
    }

    fn put_fill(&self, sink: &mut Sink) {
        let fill = &self.fill;
        let Some(gradient) = &fill.gradient else {
            sink.byte(0x00, fill.pattern.map(|pattern| pattern as u8));
            sink.color(0x01, fill.fore);
            sink.color(0x02, fill.back);
            return;
        };
        let mut data = Vec::new();
        gradient.put(&mut data);
        sink.put(0x03, &data);
        for (position, color) in &gradient.stops {
            let mut data = vec![0, 0];
            data.put_f64(*position);
            Color::put(*color, &mut data);
            sink.put(0x04, &data);
        }
    }

    pub fn write(&self, output: &mut String) {
        let mut content = String::new();
        if self.font != Font::default() {
            let mut inside = String::new();
            self.font.write("name", &mut inside);
            Tag::new("font").around(&inside, &mut content);
        }
        if let Some((id, code)) = &self.format {
            let known = |id: &u16| {
                let mut formats = ro_xlsx::BUILTIN_FORMATS.iter();
                formats.find(|(own, _)| *own == u32::from(*id))
            };
            let builtin = id.as_ref().and_then(known).map(|(_, code)| *code);
            Tag::new("numFmt")
                .with("numFmtId", id.unwrap_or(164))
                .text(
                    "formatCode",
                    code.as_deref().or(builtin).unwrap_or("General"),
                )
                .empty(&mut content);
        }
        if self.fill != Fill::default() {
            self.fill.write(&mut content);
        }
        self.alignment.write(&mut content);
        if self.border != Border::default() {
            self.border.write(false, &mut content);
        }
        self.protection.write(&mut content);
        Tag::new("dxf").around(&content, output);
    }

    pub fn of(element: Element) -> Self {
        let mut output = Self::default();
        for child in element.elements() {
            match child.name() {
                "font" => output.font = Font::of(child),
                "numFmt" => {
                    let code = child.attribute("formatCode").map(|code| code.into_owned());
                    output.format = Some((child.number("numFmtId"), code));
                }
                "fill" => output.fill = Fill::of(child),
                "alignment" => output.alignment = Alignment::of(child),
                "border" => output.border = Border::of(child),
                "protection" => output.protection = Protection::of(child),
                _ => {}
            }
        }
        output
    }
}

fn line(mut data: Bytes) -> Option<Line> {
    let color = Color::read(&mut data)?;
    Some((u32::from(data.u16()?), color))
}

/// Свойства одно за другим: вид, полный размер, данные.
#[derive(Default)]
struct Sink {
    data: Vec<u8>,
    count: u16,
}

impl Sink {
    fn put(&mut self, kind: u16, data: &[u8]) {
        self.data.put_u16(kind);
        self.data.put_u16(data.len() as u16 + 4);
        self.data.put(data);
        self.count += 1;
    }

    fn byte(&mut self, kind: u16, value: Option<u8>) {
        if let Some(value) = value {
            self.put(kind, &[value]);
        }
    }

    fn flag(&mut self, kind: u16, value: Option<bool>) {
        self.byte(kind, value.map(u8::from));
    }

    fn short(&mut self, kind: u16, value: Option<u16>) {
        if let Some(value) = value {
            self.put(kind, &value.to_le_bytes());
        }
    }

    fn color(&mut self, kind: u16, color: Option<Color>) {
        if color.is_some() {
            let mut data = Vec::new();
            Color::put(color, &mut data);
            self.put(kind, &data);
        }
    }

    fn text(&mut self, kind: u16, text: &str) {
        // Длина свойства записана двумя байтами, длиннее имён и кодов не бывает.
        let short: String = text.chars().take(255).collect();
        let mut data = Vec::new();
        data.put_u16(short.encode_utf16().count() as u16);
        data.put_utf16(&short);
        self.put(kind, &data);
    }
}
