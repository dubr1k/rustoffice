//! Оформление абзаца и символов: записывается только то, что отличается от
//! образца.

use ro_codecs::bytes::Put;
use ro_slides::shapes::{Color, Slot, Theme};
use ro_slides::{
    Align, Bullet, Caps, LevelStyle, MarkerSize, Spacing, TabKind, Tabs, TextParagraph, TextStyle,
};

use super::fonts::Fonts;
use super::records::atom;
use crate::ids;

/// Уровней у текста PowerPoint 97–2003.
pub const LEVELS: usize = 5;
/// Кегль, если он нигде не задан.
const SIZE: u32 = 1800;
/// Знак маркера, если свой не помещается в одно слово.
const DOT: u16 = 0x2022;

type Rgb = [u8; 3];

/// Абзац в единицах файла.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    is_shown: bool,
    symbol: u16,
    font: Option<u16>,
    size: Option<i16>,
    color: Option<Rgb>,
    align: u16,
    line: i16,
    before: i16,
    after: i16,
    /// Место текста и место первой строки.
    pub margin: i16,
    pub first: i16,
    /// Шаг табуляции и её позиции с их видом.
    pub tabs: (u16, Vec<(i16, u16)>),
}

/// Символы в единицах файла.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    flags: [bool; 3],
    font: u16,
    size: i16,
    color: Rgb,
    baseline: i16,
}

/// Уровни одного вида текста.
pub type Levels = Vec<(Step, Voice)>;

/// Чем переводится оформление: цвета темы и шрифты файла.
pub struct Tongue<'a> {
    pub theme: &'a Theme,
    pub fonts: &'a mut Fonts,
    /// Доли кегля и интервала, которые убраны, чтобы текст поместился.
    pub shrink: (u32, u32),
    /// Часть оформления не записана.
    pub is_rough: bool,
}

/// EMU в единицах файла, их 576 в дюйме.
pub fn units(emu: i64) -> i32 {
    let own = (emu as f64 / 1587.5).round();
    own.clamp(f64::from(i32::MIN / 4), f64::from(i32::MAX / 4)) as i32
}

fn short(emu: i64) -> i16 {
    units(emu).clamp(-32_000, 32_000) as i16
}

/// Доля строки или, со знаком минус, восьмые доли пункта.
fn spacing(own: Option<Spacing>, usual: i16, cut: u32) -> i16 {
    match own {
        None => usual,
        Some(Spacing::Percent(share)) => (share.saturating_sub(cut) / 1000).min(13_200) as i16,
        Some(Spacing::Exact(size)) => -((size.saturating_mul(8) / 100).min(32_000) as i16),
    }
}

impl Tongue<'_> {
    fn color(&self, own: Option<&Color>) -> Rgb {
        let text = Color::theme(Slot::Text1);
        let [red, green, blue, _] = own.unwrap_or(&text).resolve(self.theme);
        [red, green, blue]
    }

    fn font(&mut self, name: &str) -> u16 {
        let name = self.theme.font(name).unwrap_or(name);
        self.fonts.number(name)
    }

    pub fn step(&mut self, line: &TextParagraph, level: &LevelStyle) -> Step {
        let own = line.bullet.clone();
        let bullet = own.unwrap_or_else(|| level.bullet.clone());
        let marker = line.marker.over(&level.marker);
        let symbol = match &bullet {
            Some(Bullet::Text(text)) => {
                let mut units = text.encode_utf16();
                units.next().filter(|own| !(0xD800..0xE000).contains(own))
            }
            _ => None,
        };
        let size = marker.size.flatten().map(|own| match own {
            MarkerSize::Percent(share) => (share / 1000).clamp(25, 400) as i16,
            MarkerSize::Exact(size) => -((size / 100).clamp(1, 4000) as i16),
        });
        let color = marker.color.flatten();
        let font = marker.font.flatten();
        let margin = line.margin.unwrap_or(level.margin);
        Step {
            is_shown: bullet.is_some(),
            symbol: symbol.unwrap_or(DOT),
            font: font.map(|name| self.font(&name)),
            size,
            color: color.map(|color| self.color(Some(&color))),
            align: match line.align.unwrap_or(level.align) {
                Align::Start => 0,
                Align::Center => 1,
                Align::End => 2,
                Align::Justify => 3,
            },
            line: spacing(line.line.or(level.line), 100, self.shrink.1),
            before: spacing(line.before.or(level.before), 0, 0),
            after: spacing(line.after.or(level.after), 0, 0),
            margin: short(margin),
            first: short(margin + line.indent.unwrap_or(level.indent)),
            tabs: tabs(&line.tabs.over(&level.tabs)),
        }
    }

    pub fn voice(&mut self, own: &TextStyle, level: &LevelStyle) -> Voice {
        let own = own.over(&level.style);
        let share = u64::from(100_000 - self.shrink.0.min(90_000));
        let size = u64::from(own.centipoints.unwrap_or(SIZE)) * share / 100_000;
        let has_caps = own.caps.is_some_and(|caps| caps != Caps::None);
        let is_part = size % 100 != 0 && self.shrink.0 == 0;
        self.is_rough |= has_caps || own.strike == Some(true) || is_part;
        let is = |own: Option<bool>| own == Some(true);
        Voice {
            flags: [is(own.bold), is(own.italic), is(own.underline)],
            font: self.font(own.font.as_deref().unwrap_or("+mn-lt")),
            size: ((size + 50) / 100).clamp(1, 4000) as i16,
            color: self.color(own.color.as_ref()),
            baseline: (own.baseline.unwrap_or(0) / 1000).clamp(-100, 100) as i16,
        }
    }

    /// Уровни образца.
    pub fn levels(&mut self, own: &[LevelStyle]) -> Levels {
        let usual = LevelStyle::default();
        (0..LEVELS)
            .map(|at| {
                let level = own.get(at).unwrap_or(&usual);
                let step = self.step(&TextParagraph::default(), level);
                (step, self.voice(&TextStyle::default(), level))
            })
            .collect()
    }
}

fn color(output: &mut Vec<u8>, [red, green, blue]: Rgb) {
    // Последний байт говорит, что цвет задан прямо, а не номером в схеме.
    output.put(&[red, green, blue, 0xFE]);
}

impl Step {
    /// Поля, которых нет в `base`. `has_place` — писать ли отступы: у фигуры
    /// они лежат на линейке.
    pub fn put(&self, base: Option<&Self>, has_place: bool, output: &mut Vec<u8>) {
        let mut mask = 0_u32;
        let mut data = Vec::new();
        let is_new = |same: &dyn Fn(&Self) -> bool| base.is_none_or(|base| !same(base));
        let flags = |own: &Self| {
            u16::from(own.is_shown)
                | u16::from(own.font.is_some()) << 1
                | u16::from(own.color.is_some()) << 2
                | u16::from(own.size.is_some()) << 3
        };
        if is_new(&|own| flags(own) == flags(self)) {
            mask |= 0x0F;
            data.put_u16(flags(self));
        }
        if self.is_shown && is_new(&|own| own.is_shown && own.symbol == self.symbol) {
            mask |= 0x80;
            data.put_u16(self.symbol);
        }
        if let Some(font) = self.font.filter(|_| is_new(&|own| own.font == self.font)) {
            mask |= 0x10;
            data.put_u16(font);
        }
        if let Some(size) = self.size.filter(|_| is_new(&|own| own.size == self.size)) {
            mask |= 0x40;
            data.put_u16(size as u16);
        }
        if let Some(own) = self
            .color
            .filter(|_| is_new(&|own| own.color == self.color))
        {
            mask |= 0x20;
            color(&mut data, own);
        }
        if is_new(&|own| own.align == self.align) {
            mask |= 0x800;
            data.put_u16(self.align);
        }
        for (bit, value, is_new) in [
            (0x1000, self.line, is_new(&|own| own.line == self.line)),
            (
                0x2000,
                self.before,
                is_new(&|own| own.before == self.before),
            ),
            (0x4000, self.after, is_new(&|own| own.after == self.after)),
            (0x100, self.margin, has_place),
            (0x400, self.first, has_place),
        ] {
            if is_new {
                mask |= bit;
                data.put_u16(value as u16);
            }
        }
        if has_place && is_new(&|own| own.tabs == self.tabs) {
            mask |= 0x10_8000;
            data.put_u16(self.tabs.0);
            stops(&self.tabs.1, &mut data);
        }
        if has_place && base.is_none() {
            // Первый уровень образца PowerPoint записывает целиком, и другие
            // программы на это рассчитывают: без выравнивания по высоте,
            // переноса и направления они сбиваются на свойствах символов.
            mask |= 0x2F_0000;
            data.put_u16(0);
            data.put_u16(2);
            data.put_u16(0);
        }
        output.put_u32(mask);
        output.put(&data);
    }
}

/// Табуляция в единицах файла. Без своего шага — дюйм.
fn tabs(own: &Tabs) -> (u16, Vec<(i16, u16)>) {
    let stops = own.stops.iter().flatten().map(|stop| {
        let kind = match stop.kind {
            TabKind::Start => 0,
            TabKind::Center => 1,
            TabKind::End => 2,
            TabKind::Decimal => 3,
        };
        (short(stop.at), kind)
    });
    (
        short(own.step.unwrap_or(914_400)).max(1) as u16,
        stops.collect(),
    )
}

pub(super) fn stops(own: &[(i16, u16)], output: &mut Vec<u8>) {
    output.put_u16(own.len() as u16);
    for (at, kind) in own {
        output.put_u16(*at as u16);
        output.put_u16(*kind);
    }
}

impl Voice {
    /// `mark` — номер дополнительного описания абзаца, где лежит нумерация.
    pub fn put(&self, base: Option<&Self>, mark: Option<u8>, output: &mut Vec<u8>) {
        let mut mask = 0_u32;
        let mut data = Vec::new();
        let mut flags = 0_u16;
        for (bit, own) in self.flags.iter().enumerate() {
            if base.is_none_or(|base| base.flags[bit] != *own) {
                mask |= 1 << bit;
                flags |= u16::from(*own) << bit;
            }
        }
        if base.is_none() {
            // Тень, рельеф и прочие признаки выключены явно: без этого
            // LibreOffice включает рельеф на вложенных уровнях.
            mask |= 0xFFFF;
        }
        if let Some(mark) = mark {
            mask |= 0x3C00;
            flags |= u16::from(mark & 0x0F) << 10;
        }
        if mask != 0 {
            data.put_u16(flags);
        }
        if base.is_none_or(|base| base.font != self.font) {
            mask |= 0x1_0000;
            data.put_u16(self.font);
        }
        if base.is_none_or(|base| base.size != self.size) {
            mask |= 0x2_0000;
            data.put_u16(self.size as u16);
        }
        if base.is_none_or(|base| base.color != self.color) {
            mask |= 0x4_0000;
            color(&mut data, self.color);
        }
        if base.is_none_or(|base| base.baseline != self.baseline) {
            mask |= 0x8_0000;
            data.put_u16(self.baseline as u16);
        }
        output.put_u32(mask);
        output.put(&data);
    }
}

/// Полное описание уровней одного вида текста.
pub fn master(kind: u16, levels: &Levels) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u16(levels.len() as u16);
    for (number, (step, voice)) in levels.iter().enumerate() {
        // У дополнительных видов перед уровнем стоит его номер.
        if kind >= 5 {
            data.put_u16(number as u16);
        }
        // Первый уровень записан целиком, следующие — отличиями от прежнего:
        // так делает PowerPoint, и иначе LibreOffice сбивается.
        let base = number.checked_sub(1).and_then(|at| levels.get(at));
        step.put(base.map(|own| &own.0), true, &mut data);
        voice.put(base.map(|own| &own.1), None, &mut data);
    }
    atom(ids::MASTER_STYLE, kind, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tongue<'a>(theme: &'a Theme, fonts: &'a mut Fonts) -> Tongue<'a> {
        Tongue {
            theme,
            fonts,
            shrink: (0, 0),
            is_rough: false,
        }
    }

    #[test]
    fn the_same_look_takes_no_space() {
        let (theme, mut fonts) = (Theme::default(), Fonts::default());
        let mut tongue = tongue(&theme, &mut fonts);
        let level = LevelStyle::default();
        let step = tongue.step(&TextParagraph::default(), &level);
        let voice = tongue.voice(&TextStyle::default(), &level);
        let mut output = Vec::new();
        step.put(Some(&step), false, &mut output);
        voice.put(Some(&voice), None, &mut output);
        assert_eq!(output, [0; 8]);
    }

    #[test]
    fn spacing_is_a_share_or_eighths_of_a_point() {
        assert_eq!(spacing(Some(Spacing::Percent(90_000)), 100, 10_000), 80);
        assert_eq!(spacing(Some(Spacing::Exact(1200)), 0, 0), -96);
        assert_eq!(units(914_400), 576);
    }
}
