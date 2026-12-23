//! Оформление уровней текста: абзац, маркер и символы.

use std::cell::Cell;

use ro_codecs::bytes::Bytes;
use ro_odraw::Record;
use ro_shapes::Color;
use ro_slides::{
    Align, Bullet, Caps, Level, Marker, MarkerSize, Spacing, TabKind, TabStop, Tabs, TextStyle,
};

use super::emu;

/// Цвета страницы: фон, текст, тень, заголовок, заливка и три акцента.
pub(super) type Scheme = [[u8; 3]; 8];

/// Уровней у текста PowerPoint 97–2003.
pub(super) const LEVELS: usize = 5;

/// Маркер. Знак, шрифт и цвет хранятся, даже когда маркер выключен.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Dots {
    is_shown: Option<bool>,
    has_font: Option<bool>,
    has_color: Option<bool>,
    has_size: Option<bool>,
    symbol: Option<char>,
    font: Option<String>,
    color: Option<Color>,
    size: Option<MarkerSize>,
}

/// Частично заданный уровень в единицах файла.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Step {
    pub dots: Dots,
    pub align: Option<Align>,
    pub line: Option<Spacing>,
    pub before: Option<Spacing>,
    pub after: Option<Spacing>,
    /// Место текста и место первой строки от края фигуры.
    pub margin: Option<i32>,
    pub first: Option<i32>,
    pub tabs: Tabs,
    pub text: TextStyle,
}

impl Dots {
    fn over(&self, base: &Self) -> Self {
        Self {
            is_shown: self.is_shown.or(base.is_shown),
            has_font: self.has_font.or(base.has_font),
            has_color: self.has_color.or(base.has_color),
            has_size: self.has_size.or(base.has_size),
            symbol: self.symbol.or(base.symbol),
            font: self.font.clone().or_else(|| base.font.clone()),
            color: self.color.clone().or_else(|| base.color.clone()),
            size: self.size.or(base.size),
        }
    }

    pub fn is_set(&self) -> bool {
        *self != Self::default()
    }

    pub fn is_shown(&self) -> bool {
        self.is_shown == Some(true)
    }

    pub fn bullet(&self) -> Option<Bullet> {
        let symbol = self.symbol.unwrap_or('•');
        self.is_shown().then(|| Bullet::Text(symbol.to_string()))
    }

    pub fn marker(&self) -> Marker {
        let own = |flag: Option<bool>| flag == Some(true);
        Marker {
            color: Some(self.color.clone().filter(|_| own(self.has_color))),
            size: Some(self.size.filter(|_| own(self.has_size))),
            font: Some(self.font.clone().filter(|_| own(self.has_font))),
        }
    }
}

impl Step {
    pub fn over(&self, base: &Self) -> Self {
        Self {
            dots: self.dots.over(&base.dots),
            align: self.align.or(base.align),
            line: self.line.or(base.line),
            before: self.before.or(base.before),
            after: self.after.or(base.after),
            margin: self.margin.or(base.margin),
            first: self.first.or(base.first),
            tabs: self.tabs.over(&base.tabs),
            text: self.text.over(&base.text),
        }
    }

    /// Умолчания PowerPoint для того, что нигде не записано.
    fn plain(scheme: &Scheme) -> Self {
        Self {
            align: Some(Align::Start),
            line: Some(Spacing::Percent(100_000)),
            before: Some(Spacing::Percent(0)),
            after: Some(Spacing::Percent(0)),
            margin: Some(0),
            first: Some(0),
            text: TextStyle {
                bold: Some(false),
                italic: Some(false),
                underline: Some(false),
                strike: Some(false),
                caps: Some(Caps::None),
                baseline: Some(0),
                centipoints: Some(1800),
                color: Some(Color::rgb(scheme[1])),
                font: Some("Arial".to_owned()),
            },
            ..Self::default()
        }
    }

    pub fn level(&self) -> Level {
        let margin = self.margin.unwrap_or(0);
        Level {
            style: self.text.clone(),
            align: self.align,
            bullet: Some(self.dots.bullet()),
            marker: self.dots.marker(),
            margin: Some(emu(margin)),
            indent: Some(emu(self.first.unwrap_or(0) - margin)),
            tabs: self.tabs.clone(),
            line: self.line,
            before: self.before,
            after: self.after,
        }
    }
}

/// Чтение описаний: цвета и шрифты записаны номерами.
pub(super) struct Styles<'r> {
    pub scheme: &'r Scheme,
    pub fonts: &'r [String],
    /// Встретился ли текст с тенью или рельефом: модель их не хранит.
    pub has_relief: Cell<bool>,
}

impl Styles<'_> {
    fn font(&self, input: &mut Bytes) -> Option<Option<String>> {
        let name = self.fonts.get(usize::from(input.u16()?));
        Some(name.filter(|name| !name.is_empty()).cloned())
    }

    fn color(&self, input: &mut Bytes) -> Option<Option<Color>> {
        let [red, green, blue, index] = input.array()?;
        Some(match index {
            0..=7 => Some(Color::rgb(self.scheme[usize::from(index)])),
            0xFE => Some(Color::rgb([red, green, blue])),
            _ => None,
        })
    }

    /// Оформление абзаца. Какие поля записаны, говорит маска.
    pub fn paragraph(&self, input: &mut Bytes) -> Option<Step> {
        let mask = input.u32()?;
        let has = |bits: u32| mask & bits != 0;
        let mut step = Step::default();
        if has(0x0F) {
            let flags = input.u16()?;
            let flag = |bit: u32| (mask >> bit & 1 != 0).then_some(flags >> bit & 1 != 0);
            step.dots.is_shown = flag(0);
            step.dots.has_font = flag(1);
            step.dots.has_color = flag(2);
            step.dots.has_size = flag(3);
        }
        if has(0x80) {
            let code = input.u16()?;
            step.dots.symbol = char::from_u32(u32::from(code)).filter(|own| !own.is_control());
        }
        if has(0x10) {
            step.dots.font = self.font(input)?;
        }
        if has(0x40) {
            step.dots.size = match input.i16()? {
                own @ 25..=400 => Some(MarkerSize::Percent(own as u32 * 1000)),
                own @ -4000..=-1 => Some(MarkerSize::Exact(u32::from(own.unsigned_abs()) * 100)),
                _ => None,
            };
        }
        if has(0x20) {
            step.dots.color = self.color(input)?;
        }
        if has(0x800) {
            step.align = Some(match input.u16()? {
                0 => Align::Start,
                1 => Align::Center,
                2 => Align::End,
                _ => Align::Justify,
            });
        }
        if has(0x1000) {
            step.line = Some(spacing(input.i16()?));
        }
        if has(0x2000) {
            step.before = Some(spacing(input.i16()?));
        }
        if has(0x4000) {
            step.after = Some(spacing(input.i16()?));
        }
        if has(0x100) {
            step.margin = Some(i32::from(input.i16()?));
        }
        if has(0x400) {
            step.first = Some(i32::from(input.i16()?));
        }
        if has(0x8000) {
            step.tabs.step = distance(input)?;
        }
        if has(0x10_0000) {
            step.tabs.stops = Some(stops(input)?);
        }
        for bits in [0x1_0000, 0xE_0000, 0x20_0000] {
            if has(bits) {
                input.skip(2)?;
            }
        }
        Some(step)
    }

    /// Оформление символов и номер дополнительного описания абзаца.
    pub fn text(&self, input: &mut Bytes) -> Option<(TextStyle, u8)> {
        let mask = input.u32()?;
        let has = |bits: u32| mask & bits != 0;
        let mut style = TextStyle::default();
        let mut extra = 0;
        if has(0xFFFF) {
            let flags = input.u16()?;
            let flag = |bit: u32| (mask >> bit & 1 != 0).then_some(flags >> bit & 1 != 0);
            style.bold = flag(0);
            style.italic = flag(1);
            style.underline = flag(2);
            extra = (flags >> 10 & 0x0F) as u8;
            if flag(4) == Some(true) || flag(9) == Some(true) {
                self.has_relief.set(true);
            }
        }
        if has(0x1_0000) {
            style.font = self.font(input)?;
        }
        if has(0x20_0000) {
            input.skip(2)?;
        }
        if has(0x40_0000) {
            let font = self.font(input)?;
            style.font = style.font.or(font);
        }
        if has(0x80_0000) {
            input.skip(2)?;
        }
        if has(0x2_0000) {
            let size = input.i16()?.clamp(1, 4000);
            style.centipoints = Some(size as u32 * 100);
        }
        if has(0x4_0000) {
            style.color = self.color(input)?;
        }
        if has(0x8_0000) {
            style.baseline = Some(i32::from(input.i16()?.clamp(-100, 100)) * 1000);
        }
        Some((style, extra))
    }

    /// Уровни текста одного вида. Каждый дополняет предыдущий.
    pub fn master(&self, record: &Record) -> Vec<Step> {
        let mut input = record.input();
        let count = usize::from(input.u16().unwrap_or(0)).min(LEVELS);
        let mut output: Vec<Step> = Vec::new();
        for _ in 0..count {
            // У половинного и четвертного текста перед уровнем стоит номер.
            if record.instance >= 5 {
                input.skip(2);
            }
            let own = self.paragraph(&mut input);
            let Some((own, (text, _))) = own.zip(self.text(&mut input)) else {
                break;
            };
            let own = Step { text, ..own };
            let own = output.last().map_or(own.clone(), |last| own.over(last));
            output.push(own);
        }
        output
    }

    pub fn plain(&self) -> Step {
        Step::plain(self.scheme)
    }
}

/// Интервал: доля строки или, со знаком минус, единицы файла.
fn spacing(own: i16) -> Spacing {
    match own {
        // Единица файла — одна восьмая пункта.
        ..0 => Spacing::Exact(u32::from(own.unsigned_abs()) * 100 / 8),
        _ => Spacing::Percent(own.min(13_200) as u32 * 1000),
    }
}

/// Шаг табуляции. Нулевой не означает ничего.
fn distance(input: &mut Bytes) -> Option<Option<i64>> {
    let own = i32::from(input.u16()?);
    Some((own > 0).then(|| emu(own)))
}

/// Позиции табуляции от края текста.
fn stops(input: &mut Bytes) -> Option<Vec<TabStop>> {
    let count = input.u16()?;
    let mut stops = (0..count)
        .map(|_| {
            let at = emu(i32::from(input.i16()?));
            let kind = match input.u16()? {
                1 => TabKind::Center,
                2 => TabKind::End,
                3 => TabKind::Decimal,
                _ => TabKind::Start,
            };
            Some(TabStop { at, kind })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|stop| stop.at);
    Some(stops)
}

/// Отступы и табуляция с линейки фигуры.
pub(super) fn ruler(data: &[u8]) -> Vec<Step> {
    let mut output = vec![Step::default(); LEVELS];
    let _ = read_ruler(Bytes::new(data), &mut output);
    output
}

fn read_ruler(mut input: Bytes, levels: &mut [Step]) -> Option<()> {
    let mask = input.u32()?;
    let has = |bit: usize| mask >> bit & 1 != 0;
    if has(1) {
        input.skip(2)?;
    }
    let mut tabs = Tabs::default();
    if has(0) {
        tabs.step = distance(&mut input)?;
    }
    if has(2) {
        tabs.stops = Some(stops(&mut input)?);
    }
    // Линейка одна на все уровни фигуры.
    for level in levels.iter_mut() {
        level.tabs = tabs.clone();
    }
    for (index, level) in levels.iter_mut().enumerate() {
        if has(3 + index) {
            level.margin = Some(i32::from(input.i16()?));
        }
        if has(8 + index) {
            level.first = Some(i32::from(input.i16()?));
        }
    }
    Some(())
}

/// Накладывает уровни на базовые.
pub(super) fn over(own: &[Step], base: &[Step]) -> Vec<Step> {
    let count = own.len().max(base.len());
    let step = |list: &[Step], index: usize| {
        // Недостающий уровень похож на последний известный.
        list.get(index).or(list.last()).cloned().unwrap_or_default()
    };
    (0..count)
        .map(|index| {
            let own = own.get(index).cloned().unwrap_or_default();
            own.over(&step(base, index))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEME: Scheme = [[0; 3]; 8];

    #[test]
    fn a_level_reads_only_marked_fields() {
        let fonts = ["Arial".to_owned()];
        let styles = Styles {
            scheme: &SCHEME,
            fonts: &fonts,
            has_relief: Cell::default(),
        };
        // Маркер включён, знак «-», отступ 216 и интервал 90 процентов.
        let mut data = 0x1181_u32.to_le_bytes().to_vec();
        for own in [1_u16, 0x2D, 90, 216] {
            data.extend(own.to_le_bytes());
        }
        let mut input = Bytes::new(&data);
        let step = styles.paragraph(&mut input).unwrap();
        assert!(input.is_empty());
        assert_eq!(step.dots.bullet(), Some(Bullet::Text("-".into())));
        assert_eq!(step.line, Some(Spacing::Percent(90_000)));
        assert_eq!((step.margin, step.first), (Some(216), None));
    }

    #[test]
    fn negative_spacing_is_exact() {
        assert_eq!(spacing(-80), Spacing::Exact(1000));
    }
}
