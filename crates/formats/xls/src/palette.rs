//! Цвета книги: палитра из 56 цветов и точные цвета, которые добавил Excel
//! 2007.

use ro_codecs::bytes::Bytes;
use ro_shapes::{Color, ColorChange, Theme};

/// Цвета, которые нельзя изменить.
const FIXED: [u32; 8] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
];

/// Палитра новой книги.
const USUAL: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];

/// Тема Office 2007: её цвета книга хранит номерами.
const THEME: [u32; 12] = [
    0xFFFFFF, 0x000000, 0xEEECE1, 0x1F497D, 0x4F81BD, 0xC0504D, 0x9BBB59, 0x8064A2, 0x4BACC6,
    0xF79646, 0x0000FF, 0x800080,
];

/// Цвета палитры новой книги.
pub fn usual() -> [[u8; 3]; 56] {
    USUAL.map(rgb)
}

fn rgb(color: u32) -> [u8; 3] {
    let [_, red, green, blue] = color.to_be_bytes();
    [red, green, blue]
}

#[derive(Debug, Clone)]
pub struct Palette {
    colors: [[u8; 3]; 56],
    /// Своя тема вместо обычной: её цвета берутся из палитры.
    pub has_own_theme: bool,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            colors: usual(),
            has_own_theme: false,
        }
    }
}

impl Palette {
    /// Своя палитра книги.
    pub fn record(&mut self, mut input: Bytes) -> Option<()> {
        let count = usize::from(input.u16()?);
        for color in self.colors.iter_mut().take(count) {
            let [red, green, blue, _] = input.array()?;
            *color = [red, green, blue];
        }
        Some(())
    }

    /// Цвет по номеру. `None` — автоматический.
    pub fn color(&self, index: u16) -> Option<[u8; 3]> {
        let index = usize::from(index);
        match index {
            0..8 => Some(rgb(FIXED[index])),
            8..64 => Some(self.colors[index - 8]),
            _ => None,
        }
    }

    /// Точный цвет из расширения. `None` — он не лучше цвета палитры.
    pub fn full(&self, input: &mut Bytes) -> Option<[u8; 3]> {
        let kind = input.u16()?;
        let tint = f64::from(input.i16()?) / 32_767.0;
        let value = input.array::<4>()?;
        input.skip(8)?;
        self.exact(kind, tint, value)
    }

    /// Цвет условного формата: оттенок в нём записан дробным числом.
    pub fn precise(&self, input: &mut Bytes) -> Option<[u8; 3]> {
        let kind = input.u32()?;
        let value = input.array::<4>()?;
        let tint = input.f64()?;
        self.exact(kind as u16, tint, value)
    }

    fn exact(&self, kind: u16, tint: f64, value: [u8; 4]) -> Option<[u8; 3]> {
        let index = u32::from_le_bytes(value);
        let base = match kind {
            1 => self.color(u16::try_from(index).ok()?)?,
            2 => [value[0], value[1], value[2]],
            3 if !self.has_own_theme => rgb(*THEME.get(index as usize)?),
            _ => return None,
        };
        if tint == 0.0 {
            return Some(base);
        }
        let amount = |share: f64| (share * 100_000.0).round() as i32;
        let color = Color::rgb(base);
        let color = if tint < 0.0 {
            color.with(ColorChange::LightScale, amount(1.0 + tint))
        } else {
            color
                .with(ColorChange::LightScale, amount(1.0 - tint))
                .with(ColorChange::LightShift, amount(tint))
        };
        let [red, green, blue, _] = color.resolve(&Theme::default());
        Some([red, green, blue])
    }
}
