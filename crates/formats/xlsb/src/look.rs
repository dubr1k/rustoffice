//! Выравнивание, защита и ссылка на оформление ячейки (XF).

use ro_codecs::bytes::{Bytes, Put};

use crate::xml::{Element, Tag, word};

pub const HORIZONTAL: &[&str] = &[
    "general",
    "left",
    "center",
    "right",
    "fill",
    "justify",
    "centerContinuous",
    "distributed",
];

pub const VERTICAL: &[&str] = &["top", "center", "bottom", "justify", "distributed"];

/// Обычное вертикальное выравнивание — по нижнему краю.
const BOTTOM: u8 = 2;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Alignment {
    pub horizontal: Option<u8>,
    pub vertical: Option<u8>,
    pub rotation: Option<u8>,
    pub indent: Option<u16>,
    pub relative: Option<i16>,
    pub wrap: Option<bool>,
    pub last: Option<bool>,
    pub shrink: Option<bool>,
    pub reading: Option<u8>,
}

impl Alignment {
    pub fn write(&self, output: &mut String) {
        if *self == Self::default() {
            return;
        }
        let flag = |value: Option<bool>| value.map(u8::from);
        let choice = |words, value: Option<u8>| word(words, u32::from(value?));
        Tag::new("alignment")
            .maybe("horizontal", choice(HORIZONTAL, self.horizontal))
            .maybe("vertical", choice(VERTICAL, self.vertical))
            .maybe("textRotation", self.rotation)
            .maybe("wrapText", flag(self.wrap))
            .maybe("indent", self.indent)
            .maybe("relativeIndent", self.relative)
            .maybe("justifyLastLine", flag(self.last))
            .maybe("shrinkToFit", flag(self.shrink))
            .maybe("readingOrder", self.reading)
            .empty(output);
    }

    pub fn of(element: Element) -> Self {
        let flag = |name: &str| {
            let is_set = element.attribute(name).is_some();
            is_set.then(|| element.flag(name, false))
        };
        let choice = |name: &str, words| element.choice(name, words).map(|index| index as u8);
        Self {
            horizontal: choice("horizontal", HORIZONTAL),
            vertical: choice("vertical", VERTICAL),
            rotation: element.number("textRotation"),
            indent: element.number("indent"),
            relative: element.number("relativeIndent"),
            wrap: flag("wrapText"),
            last: flag("justifyLastLine"),
            shrink: flag("shrinkToFit"),
            reading: element.number("readingOrder"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Protection {
    pub locked: Option<bool>,
    pub hidden: Option<bool>,
}

impl Protection {
    pub fn write(self, output: &mut String) {
        if self != Self::default() {
            Tag::new("protection")
                .maybe("locked", self.locked.map(u8::from))
                .maybe("hidden", self.hidden.map(u8::from))
                .empty(output);
        }
    }

    pub fn of(element: Element) -> Self {
        let flag = |name: &str| {
            let is_set = element.attribute(name).is_some();
            is_set.then(|| element.flag(name, false))
        };
        Self {
            locked: flag("locked"),
            hidden: flag("hidden"),
        }
    }
}

/// Группы свойств в порядке битов записи.
const GROUPS: [&str; 6] = [
    "applyNumberFormat",
    "applyFont",
    "applyAlignment",
    "applyBorder",
    "applyFill",
    "applyProtection",
];

const NO_PARENT: u16 = 0xFFFF;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Xf {
    /// Стиль, от которого оформление происходит. У самих стилей его нет.
    pub parent: Option<u16>,
    pub format: u16,
    pub font: u16,
    pub fill: u16,
    pub border: u16,
    pub alignment: Alignment,
    pub protection: Protection,
    pub has_button: bool,
    pub has_prefix: bool,
    /// Действующие группы свойств.
    pub applied: [bool; 6],
}

impl Xf {
    pub fn read(mut input: Bytes) -> Option<Self> {
        let parent = input.u16()?;
        let is_style = parent == NO_PARENT;
        let (format, font) = (input.u16()?, input.u16()?);
        let (fill, border) = (input.u16()?, input.u16()?);
        let (rotation, indent) = (input.u8()?, input.u8()?);
        let flags = input.u16()?;
        let groups = input.u16()?;
        let on = |bit: u16| (flags & bit != 0).then_some(true);
        let known = |value: u16| (value != 0).then_some(value as u8);
        let vertical = (flags >> 3 & 7) as u8;
        Some(Self {
            parent: (!is_style).then_some(parent),
            format,
            font,
            fill,
            border,
            alignment: Alignment {
                horizontal: known(flags & 7),
                vertical: (vertical != BOTTOM).then_some(vertical),
                rotation: known(u16::from(rotation)),
                indent: (indent != 0).then_some(u16::from(indent)),
                relative: None,
                wrap: on(0x40),
                last: on(0x80),
                shrink: on(0x100),
                reading: known(flags >> 10 & 3),
            },
            protection: Protection {
                locked: (flags & 0x1000 == 0).then_some(false),
                hidden: on(0x2000),
            },
            has_button: flags & 0x4000 != 0,
            has_prefix: flags & 0x8000 != 0,
            // У стиля бит означает, что группу он не меняет.
            applied: std::array::from_fn(|bit| (groups >> bit & 1 != 0) != is_style),
        })
    }

    pub fn data(&self) -> Vec<u8> {
        let mut output = Vec::new();
        output.put_u16(self.parent.unwrap_or(NO_PARENT));
        output.put_u16(self.format);
        output.put_u16(self.font);
        output.put_u16(self.fill);
        output.put_u16(self.border);
        let look = &self.alignment;
        output.put_u8(look.rotation.unwrap_or(0));
        output.put_u8(look.indent.unwrap_or(0).min(250) as u8);
        let flag = |value: Option<bool>, bit: u16| if value == Some(true) { bit } else { 0 };
        let flags = u16::from(look.horizontal.unwrap_or(0) & 7)
            | u16::from(look.vertical.unwrap_or(BOTTOM) & 7) << 3
            | flag(look.wrap, 0x40)
            | flag(look.last, 0x80)
            | flag(look.shrink, 0x100)
            | u16::from(look.reading.unwrap_or(0) & 3) << 10
            | flag(Some(self.protection.locked != Some(false)), 0x1000)
            | flag(self.protection.hidden, 0x2000)
            | flag(Some(self.has_button), 0x4000)
            | flag(Some(self.has_prefix), 0x8000);
        output.put_u16(flags);
        let is_style = self.parent.is_none();
        let groups = self.applied.map(|applied| applied != is_style);
        output.put_u16(crate::record::bits(&groups) as u16);
        output
    }

    pub fn write(&self, output: &mut String) {
        let is_style = self.parent.is_none();
        let mut tag = Tag::new("xf")
            .with("numFmtId", self.format)
            .with("fontId", self.font)
            .with("fillId", self.fill)
            .with("borderId", self.border)
            .maybe("xfId", self.parent)
            .on("quotePrefix", self.has_prefix)
            .on("pivotButton", self.has_button);
        for (name, applied) in GROUPS.iter().zip(self.applied) {
            // По умолчанию группы стиля действуют, а группы ячейки нет.
            tag = if is_style {
                tag.off(name, applied)
            } else {
                tag.on(name, applied)
            };
        }
        let mut content = String::new();
        self.alignment.write(&mut content);
        self.protection.write(&mut content);
        tag.around(&content, output);
    }

    pub fn of(element: Element, is_style: bool) -> Self {
        let index = |name: &str| element.number(name).unwrap_or(0);
        let alignment = element.child("alignment").map(Alignment::of);
        let protection = element.child("protection").map(Protection::of);
        Self {
            parent: (!is_style).then(|| index("xfId")),
            format: index("numFmtId"),
            font: index("fontId"),
            fill: index("fillId"),
            border: index("borderId"),
            alignment: alignment.unwrap_or_default(),
            protection: protection.unwrap_or_default(),
            has_button: element.flag("pivotButton", false),
            has_prefix: element.flag("quotePrefix", false),
            applied: GROUPS.map(|name| element.flag(name, is_style)),
        }
    }
}
