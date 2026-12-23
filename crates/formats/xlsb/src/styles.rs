//! Часть с оформлением книги.

use ro_codecs::bytes::{Bytes, Put};

use crate::XlsbError;
use crate::color::{Color, components};
use crate::differential::Differential;
use crate::font::Font;
use crate::ids;
use crate::look::Xf;
use crate::paint::{Border, Fill};
use crate::record::{Fields, PutFields, Records, bits, put};
use crate::xml::{Element, Tag, close, root, word};

/// Части стиля таблицы по номерам записи.
const PARTS: &[&str] = &[
    "wholeTable",
    "headerRow",
    "totalRow",
    "firstColumn",
    "lastColumn",
    "firstRowStripe",
    "secondRowStripe",
    "firstColumnStripe",
    "secondColumnStripe",
    "firstHeaderCell",
    "lastHeaderCell",
    "firstTotalCell",
    "lastTotalCell",
    "firstSubtotalColumn",
    "secondSubtotalColumn",
    "thirdSubtotalColumn",
    "firstSubtotalRow",
    "secondSubtotalRow",
    "thirdSubtotalRow",
    "blankRow",
    "firstColumnSubheading",
    "secondColumnSubheading",
    "thirdColumnSubheading",
    "firstRowSubheading",
    "secondRowSubheading",
    "thirdRowSubheading",
    "pageFieldLabels",
    "pageFieldValues",
];

/// Именованный стиль ячейки.
#[derive(Debug, Clone, Default, PartialEq)]
struct Named {
    xf: u32,
    name: Option<String>,
    builtin: Option<u8>,
    level: u8,
    is_hidden: bool,
    is_custom: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct TableStyle {
    name: String,
    is_pivot: bool,
    is_table: bool,
    /// Часть таблицы, ширина полосы и номер условного оформления.
    parts: Vec<(u32, u32, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Styles {
    formats: Vec<(u16, String)>,
    pub fonts: Vec<Font>,
    fills: Vec<Fill>,
    borders: Vec<Border>,
    style_xfs: Vec<Xf>,
    cell_xfs: Vec<Xf>,
    named: Vec<Named>,
    differentials: Vec<Differential>,
    table_styles: Vec<TableStyle>,
    /// Стили новых таблиц и сводных таблиц.
    defaults: [Option<String>; 2],
    indexed: Vec<[u8; 3]>,
    recent: Vec<Color>,
}

impl Styles {
    pub fn read(part: &str, data: &[u8]) -> Result<Self, XlsbError> {
        let mut styles = Self::default();
        let mut is_style_xf = false;
        // Оформление для старых и новых версий записано парой, нужно второе.
        let mut choice = Choice::default();
        for record in Records::open(part, data)? {
            let input = record.data;
            match record.id {
                ids::CHOICE_BEGIN => choice.is_inside = true,
                ids::CHOICE_END => choice.is_inside = false,
                ids::BEGIN_STYLE_XFS => is_style_xf = true,
                ids::BEGIN_CELL_XFS => is_style_xf = false,
                ids::NUMBER_FORMAT => styles.format(input),
                ids::FONT => styles.fonts.push(Font::read(input).unwrap_or_default()),
                ids::FILL => styles.fills.push(Fill::read(input).unwrap_or_default()),
                ids::BORDER => {
                    let border = Border::read(input).unwrap_or_default();
                    styles.borders.push(border);
                }
                ids::XF => {
                    let xf = Xf::read(input).unwrap_or_default();
                    if is_style_xf {
                        styles.style_xfs.push(Xf { parent: None, ..xf });
                    } else {
                        let parent = xf.parent.or(Some(0));
                        styles.cell_xfs.push(Xf { parent, ..xf });
                    }
                }
                ids::CELL_STYLE => styles.named.extend(Named::read(input)),
                ids::DIFFERENTIAL => {
                    let differential = Differential::read(input).unwrap_or_default();
                    if choice.is_second() {
                        styles.differentials.pop();
                    }
                    styles.differentials.push(differential);
                }
                ids::BEGIN_TABLE_STYLES => {
                    let mut input = input;
                    if input.skip(4).is_some() {
                        styles.defaults = [(); 2].map(|()| input.maybe_string().flatten());
                    }
                }
                ids::BEGIN_TABLE_STYLE => styles.table_styles.extend(TableStyle::read(input)),
                ids::TABLE_STYLE_PART => {
                    let mut input = input;
                    let mut next = || input.u32();
                    if let (Some(style), Some(kind), Some(size), Some(look)) =
                        (styles.table_styles.last_mut(), next(), next(), next())
                    {
                        style.parts.push((kind, size, look));
                    }
                }
                ids::INDEXED_COLOR => {
                    let mut input = input;
                    styles.indexed.extend(input.array::<3>());
                }
                ids::RECENT_COLOR => {
                    let mut input = input;
                    styles.recent.extend(Color::read(&mut input).flatten());
                }
                _ => {}
            }
        }
        Ok(styles)
    }

    fn format(&mut self, mut input: Bytes) {
        let Some((id, code)) = input.u16().zip(input.string()) else {
            return;
        };
        match self.formats.iter_mut().find(|(own, _)| *own == id) {
            Some((_, own)) => *own = code,
            None => self.formats.push((id, code)),
        }
    }

    pub fn data(&self) -> Vec<u8> {
        let mut output = Vec::new();
        put(&mut output, ids::BEGIN_STYLES, &[]);
        let formats = self.formats.iter().map(|(id, code)| {
            let mut data = Vec::new();
            data.put_u16(*id);
            data.put_string(code);
            data
        });
        list(
            &mut output,
            [ids::BEGIN_NUMBER_FORMATS, ids::NUMBER_FORMAT],
            formats,
        );
        let fonts = self.fonts.iter().map(Font::data);
        list(&mut output, [ids::BEGIN_FONTS, ids::FONT], fonts);
        let fills = self.fills.iter().map(Fill::data);
        list(&mut output, [ids::BEGIN_FILLS, ids::FILL], fills);
        let borders = self.borders.iter().map(Border::data);
        list(&mut output, [ids::BEGIN_BORDERS, ids::BORDER], borders);
        let xfs = self.style_xfs.iter().map(Xf::data);
        list(&mut output, [ids::BEGIN_STYLE_XFS, ids::XF], xfs);
        let xfs = self.cell_xfs.iter().map(Xf::data);
        list(&mut output, [ids::BEGIN_CELL_XFS, ids::XF], xfs);
        let named = self.named.iter().map(Named::data);
        list(
            &mut output,
            [ids::BEGIN_CELL_STYLES, ids::CELL_STYLE],
            named,
        );
        // Этот список должен быть в файле, даже пустой.
        count(
            &mut output,
            ids::BEGIN_DIFFERENTIALS,
            self.differentials.len(),
        );
        for differential in &self.differentials {
            put(&mut output, ids::DIFFERENTIAL, &differential.data());
        }
        put(&mut output, ids::END_DIFFERENTIALS, &[]);
        self.put_table_styles(&mut output);
        self.put_palette(&mut output);
        put(&mut output, ids::END_STYLES, &[]);
        output
    }

    fn put_table_styles(&self, output: &mut Vec<u8>) {
        let mut data = Vec::new();
        data.put_u32(self.table_styles.len() as u32);
        for name in &self.defaults {
            data.put_maybe(name.as_deref());
        }
        put(output, ids::BEGIN_TABLE_STYLES, &data);
        for style in &self.table_styles {
            let mut data = Vec::new();
            data.put_u16(bits(&[false, style.is_pivot, style.is_table]) as u16);
            data.put_u32(style.parts.len() as u32);
            data.put_string(&style.name);
            put(output, ids::BEGIN_TABLE_STYLE, &data);
            for (kind, size, look) in &style.parts {
                let mut data = Vec::new();
                for value in [kind, size, look] {
                    data.put_u32(*value);
                }
                put(output, ids::TABLE_STYLE_PART, &data);
            }
            put(output, ids::END_TABLE_STYLE, &[]);
        }
        put(output, ids::END_TABLE_STYLES, &[]);
    }

    fn put_palette(&self, output: &mut Vec<u8>) {
        // Своя палитра бывает только полной.
        let has_indexed = self.indexed.len() >= 64;
        if !has_indexed && self.recent.is_empty() {
            return;
        }
        put(output, ids::BEGIN_PALETTE, &[]);
        if has_indexed {
            put(output, ids::BEGIN_INDEXED_COLORS, &[]);
            for [red, green, blue] in &self.indexed[..64] {
                put(output, ids::INDEXED_COLOR, &[*red, *green, *blue, 0]);
            }
            put(output, ids::END_INDEXED_COLORS, &[]);
        }
        if !self.recent.is_empty() {
            put(output, ids::BEGIN_RECENT_COLORS, &[]);
            for color in self.recent.iter().take(10) {
                let mut data = Vec::new();
                Color::put(Some(*color), &mut data);
                put(output, ids::RECENT_COLOR, &data);
            }
            put(output, ids::END_RECENT_COLORS, &[]);
        }
        put(output, ids::END_PALETTE, &[]);
    }

    pub fn write(&self) -> String {
        let mut output = root("styleSheet");
        if !self.formats.is_empty() {
            Tag::new("numFmts")
                .with("count", self.formats.len())
                .open(&mut output);
            for (id, code) in &self.formats {
                Tag::new("numFmt")
                    .with("numFmtId", id)
                    .text("formatCode", code)
                    .empty(&mut output);
            }
            close("numFmts", &mut output);
        }
        group("fonts", &self.fonts, &mut output, |font, output| {
            let mut content = String::new();
            font.write("name", &mut content);
            Tag::new("font").around(&content, output);
        });
        group("fills", &self.fills, &mut output, Fill::write);
        group("borders", &self.borders, &mut output, |border, output| {
            border.write(true, output);
        });
        group("cellStyleXfs", &self.style_xfs, &mut output, Xf::write);
        group("cellXfs", &self.cell_xfs, &mut output, Xf::write);
        group("cellStyles", &self.named, &mut output, Named::write);
        group(
            "dxfs",
            &self.differentials,
            &mut output,
            Differential::write,
        );
        let mut content = String::new();
        for style in &self.table_styles {
            style.write(&mut content);
        }
        Tag::new("tableStyles")
            .with("count", self.table_styles.len())
            .maybe_text("defaultTableStyle", self.defaults[0].as_deref())
            .maybe_text("defaultPivotStyle", self.defaults[1].as_deref())
            .around(&content, &mut output);
        self.write_palette(&mut output);
        close("styleSheet", &mut output);
        output
    }

    fn write_palette(&self, output: &mut String) {
        let mut content = String::new();
        if !self.indexed.is_empty() {
            Tag::new("indexedColors").open(&mut content);
            for [red, green, blue] in &self.indexed {
                Tag::new("rgbColor")
                    .with("rgb", format_args!("00{red:02X}{green:02X}{blue:02X}"))
                    .empty(&mut content);
            }
            close("indexedColors", &mut content);
        }
        if !self.recent.is_empty() {
            Tag::new("mruColors").open(&mut content);
            for color in &self.recent {
                color.write("color", &mut content);
            }
            close("mruColors", &mut content);
        }
        if !content.is_empty() {
            Tag::new("colors").around(&content, output);
        }
    }

    pub fn of(root: Element) -> Self {
        let mut styles = Self::default();
        for group in root.elements() {
            let items = group.elements();
            match group.name() {
                "numFmts" => styles.formats.extend(items.filter_map(|item| {
                    let code = item.attribute("formatCode")?.into_owned();
                    Some((item.number("numFmtId")?, code))
                })),
                "fonts" => styles.fonts.extend(items.map(Font::of)),
                "fills" => styles.fills.extend(items.map(Fill::of)),
                "borders" => styles.borders.extend(items.map(Border::of)),
                "cellStyleXfs" => styles
                    .style_xfs
                    .extend(items.map(|item| Xf::of(item, true))),
                "cellXfs" => styles
                    .cell_xfs
                    .extend(items.map(|item| Xf::of(item, false))),
                "cellStyles" => styles.named.extend(items.map(Named::of)),
                "dxfs" => styles.differentials.extend(items.map(Differential::of)),
                "tableStyles" => {
                    styles.defaults = ["defaultTableStyle", "defaultPivotStyle"]
                        .map(|name| group.attribute(name).map(|value| value.into_owned()));
                    styles.table_styles.extend(items.map(TableStyle::of));
                }
                "colors" => styles.palette(group),
                _ => {}
            }
        }
        styles.complete();
        styles
    }

    fn palette(&mut self, group: Element) {
        if let Some(list) = group.child("indexedColors") {
            self.indexed.extend(list.elements().map(|item| {
                let rgb = item.attribute("rgb").and_then(|text| components(&text));
                let [_, red, green, blue] = rgb.unwrap_or_default();
                [red, green, blue]
            }));
        }
        if let Some(list) = group.child("mruColors") {
            self.recent.extend(list.elements().filter_map(Color::of));
        }
    }

    /// Без основных списков Excel файл не открывает.
    fn complete(&mut self) {
        if self.fonts.is_empty() {
            self.fonts.push(Font::default());
        }
        while self.fills.len() < 2 {
            let pattern = if self.fills.is_empty() { 0 } else { 17 };
            self.fills.push(Fill {
                pattern: Some(pattern),
                ..Fill::default()
            });
        }
        if self.borders.is_empty() {
            self.borders.push(Border::default());
        }
        if self.style_xfs.is_empty() {
            self.style_xfs.push(Xf {
                applied: [true; 6],
                ..Xf::default()
            });
        }
        if self.cell_xfs.is_empty() {
            self.cell_xfs.push(Xf {
                parent: Some(0),
                ..Xf::default()
            });
        }
        if self.named.is_empty() {
            self.named.push(Named {
                name: Some("Normal".to_owned()),
                builtin: Some(0),
                ..Named::default()
            });
        }
    }

    /// Номер шрифта куска текста. Новый шрифт добавляется в книгу.
    pub fn font(&mut self, font: Font) -> u16 {
        let known = self.fonts.iter().rposition(|own| *own == font);
        let index = known.unwrap_or_else(|| {
            self.fonts.push(font);
            self.fonts.len() - 1
        });
        u16::try_from(index).unwrap_or(0)
    }
}

/// Пара блоков для разных версий программы.
#[derive(Default)]
struct Choice {
    is_inside: bool,
    has_first: bool,
}

impl Choice {
    /// Вызывается на каждой записи оформления: вторая ли это в паре.
    fn is_second(&mut self) -> bool {
        let is_second = self.is_inside && self.has_first;
        self.has_first = self.is_inside && !self.has_first;
        is_second
    }
}

fn count(output: &mut Vec<u8>, id: u16, count: usize) {
    put(output, id, &(count as u32).to_le_bytes());
}

/// Список записей с числом в начале. Пустой не записывается. Конец списка
/// всегда имеет следующий номер после начала.
fn list(output: &mut Vec<u8>, ids: [u16; 2], items: impl ExactSizeIterator<Item = Vec<u8>>) {
    if items.len() == 0 {
        return;
    }
    count(output, ids[0], items.len());
    for item in items {
        put(output, ids[1], &item);
    }
    put(output, ids[0] + 1, &[]);
}

fn group<T>(
    name: &'static str,
    items: &[T],
    output: &mut String,
    mut write: impl FnMut(&T, &mut String),
) {
    Tag::new(name).with("count", items.len()).open(output);
    for item in items {
        write(item, output);
    }
    close(name, output);
}

impl Named {
    fn read(mut input: Bytes) -> Option<Self> {
        let xf = input.u32()?;
        let flags = input.u16()?;
        let (builtin, level) = (input.u8()?, input.u8()?);
        Some(Self {
            xf,
            name: input.maybe_string()?,
            builtin: (flags & 1 != 0).then_some(builtin),
            level,
            is_hidden: flags & 2 != 0,
            is_custom: flags & 4 != 0,
        })
    }

    fn data(&self) -> Vec<u8> {
        let mut output = Vec::new();
        output.put_u32(self.xf);
        let flags = [self.builtin.is_some(), self.is_hidden, self.is_custom];
        output.put_u16(bits(&flags) as u16);
        output.put(&[self.builtin.unwrap_or(0), self.level]);
        output.put_maybe(self.name.as_deref());
        output
    }

    fn write(&self, output: &mut String) {
        // Уровень есть только у стилей структуры.
        let level = matches!(self.builtin, Some(1 | 2)).then_some(self.level);
        Tag::new("cellStyle")
            .maybe_text("name", self.name.as_deref())
            .with("xfId", self.xf)
            .maybe("builtinId", self.builtin)
            .maybe("iLevel", level)
            .on("hidden", self.is_hidden)
            .on("customBuiltin", self.is_custom)
            .empty(output);
    }

    fn of(element: Element) -> Self {
        // Номера выше байта в двоичной записи не помещаются.
        let builtin = element.number("builtinId");
        Self {
            xf: element.number("xfId").unwrap_or(0),
            name: element.attribute("name").map(|name| name.into_owned()),
            builtin,
            level: element.number("iLevel").unwrap_or(0),
            is_hidden: element.flag("hidden", false),
            is_custom: builtin.is_some() && element.flag("customBuiltin", false),
        }
    }
}

impl TableStyle {
    fn read(mut input: Bytes) -> Option<Self> {
        let flags = input.u16()?;
        input.skip(4)?;
        Some(Self {
            name: input.string()?,
            is_pivot: flags & 2 != 0,
            is_table: flags & 4 != 0,
            parts: Vec::new(),
        })
    }

    fn write(&self, output: &mut String) {
        let mut content = String::new();
        for (kind, size, look) in &self.parts {
            let Some(kind) = word(PARTS, *kind) else {
                continue;
            };
            Tag::new("tableStyleElement")
                .with("type", kind)
                .maybe("size", (*size > 1).then_some(size))
                .maybe("dxfId", (*look != u32::MAX).then_some(look))
                .empty(&mut content);
        }
        Tag::new("tableStyle")
            .text("name", &self.name)
            .off("pivot", self.is_pivot)
            .off("table", self.is_table)
            .with("count", self.parts.len())
            .around(&content, output);
    }

    fn of(element: Element) -> Self {
        let part = |item: Element| {
            let kind = item.choice("type", PARTS)?;
            let look = item.number("dxfId").unwrap_or(u32::MAX);
            Some((kind, item.number("size").unwrap_or(1), look))
        };
        Self {
            name: element.attribute("name").unwrap_or_default().into_owned(),
            is_pivot: element.flag("pivot", true),
            is_table: element.flag("table", true),
            parts: element.elements().filter_map(part).collect(),
        }
    }
}
