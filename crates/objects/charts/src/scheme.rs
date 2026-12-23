//! Цвета рядов: палитра темы, её оттенки и серые тона.

use crate::Chart;

/// Палитра рядов на белом фоне, различимая и при нарушениях цветового зрения.
/// Нужна документу без темы.
const OWN: [[u8; 3]; 8] = [
    [0x1F, 0x6F, 0xC4],
    [0xD9, 0x6B, 0x12],
    [0x2A, 0x8C, 0x62],
    [0xA8, 0x3A, 0x7B],
    [0xB8, 0x8A, 0x00],
    [0x5A, 0x55, 0xB5],
    [0x3B, 0x9A, 0xB2],
    [0x7A, 0x7A, 0x74],
];
const TEXT: [u8; 3] = [0x3C, 0x3F, 0x43];
const PALE_TEXT: [u8; 3] = [0xF2, 0xF2, 0xF2];

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Scheme {
    /// Разные цвета темы.
    #[default]
    Colorful,
    /// Оттенки одного цвета темы, номер с нуля.
    Shades(u8),
    Gray,
}

impl Scheme {
    pub const ALL: [Self; 8] = [
        Self::Colorful,
        Self::Shades(0),
        Self::Shades(1),
        Self::Shades(2),
        Self::Shades(3),
        Self::Shades(4),
        Self::Shades(5),
        Self::Gray,
    ];

    /// Цвет ряда или точки с номером `index` из `count`.
    pub fn color(self, accents: &[[u8; 3]], index: usize, count: usize) -> [u8; 3] {
        let accents = if accents.is_empty() { &OWN } else { accents };
        let base = match self {
            Self::Colorful => {
                let color = accents[index % accents.len()];
                // Когда цвета темы кончились, идут их тёмные и светлые тона.
                return match index / accents.len() % 3 {
                    0 => color,
                    1 => mix(color, [0; 3], 0.4),
                    _ => mix(color, [255; 3], 0.4),
                };
            }
            Self::Shades(accent) => accents[usize::from(accent) % accents.len()],
            Self::Gray => [0x7F; 3],
        };
        // От тёмного к светлому, единственный ряд — чистым цветом.
        let place = (index % count.max(1)) as f64 + 0.5;
        let place = place / count.max(1) as f64 * 2.0 - 1.0;
        match place < 0.0 {
            true => mix(base, [0; 3], -place * 0.5),
            false => mix(base, [255; 3], place * 0.6),
        }
    }
}

fn mix(color: [u8; 3], other: [u8; 3], share: f64) -> [u8; 3] {
    std::array::from_fn(|index| {
        let (own, other) = (f64::from(color[index]), f64::from(other[index]));
        (own + (other - own) * share).round() as u8
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// Цвет ряда или сектора по порядку в палитре диаграммы.
    Accent(usize),
    Exact([u8; 3]),
    Text,
    Grid,
}

impl Chart {
    pub fn color(&self, paint: Paint) -> [u8; 3] {
        match paint {
            Paint::Accent(index) => self.scheme.color(&self.accents, index, self.shades()),
            Paint::Exact(value) => value,
            Paint::Text => self.ink.unwrap_or(match self.is_dark() {
                true => PALE_TEXT,
                false => TEXT,
            }),
            Paint::Grid => match self.is_dark() {
                true => mix(self.background.unwrap_or_default(), [255; 3], 0.3),
                false => [0xDA, 0xDA, 0xD6],
            },
        }
    }

    fn is_dark(&self) -> bool {
        let light = |[red, green, blue]: [u8; 3]| {
            u32::from(red) * 3 + u32::from(green) * 6 + u32::from(blue)
        };
        self.background.is_some_and(|color| light(color) < 1100)
    }

    /// Цвет ряда на экране: собственный или из палитры.
    pub fn series_color(&self, series: usize) -> [u8; 3] {
        let own = self.series.get(series).and_then(|own| own.color);
        own.unwrap_or_else(|| self.color(Paint::Accent(self.accent(series))))
    }

    /// Номер цвета ряда в палитре.
    pub(crate) fn accent(&self, series: usize) -> usize {
        let own = self.series.get(series).and_then(|own| own.accent);
        own.unwrap_or(series)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shades_differ_and_colors_do_not_repeat() {
        for scheme in Scheme::ALL {
            let mut colors: Vec<_> = (0..6).map(|index| scheme.color(&[], index, 6)).collect();
            colors.sort_unstable();
            colors.dedup();
            assert_eq!(colors.len(), 6, "{scheme:?}");
        }
        assert_eq!(Scheme::Shades(0).color(&[[10, 20, 30]], 0, 1), [10, 20, 30]);
        assert_ne!(
            Scheme::Colorful.color(&[[10, 20, 30]], 0, 2),
            Scheme::Colorful.color(&[[10, 20, 30]], 1, 2)
        );
    }
}
