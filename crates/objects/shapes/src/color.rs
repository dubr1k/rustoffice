//! Цвет темы с поправками и его вычисление.

/// Красный, зелёный, синий и непрозрачность.
pub type Rgba = [u8; 4];

/// Место цвета в теме. Первые четыре имени проходят через карту образца:
/// на тёмном образце «текст 1» бывает светлым.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Slot {
    Text1,
    Background1,
    Text2,
    Background2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Link,
    VisitedLink,
    Dark1,
    Light1,
    Dark2,
    Light2,
}

impl Slot {
    /// Цвета, из которых выбирает пользователь.
    pub const PICKED: [Slot; 10] = [
        Self::Background1,
        Self::Text1,
        Self::Background2,
        Self::Text2,
        Self::Accent1,
        Self::Accent2,
        Self::Accent3,
        Self::Accent4,
        Self::Accent5,
        Self::Accent6,
    ];

    const NAMES: [(Slot, &'static str); 16] = [
        (Self::Text1, "tx1"),
        (Self::Background1, "bg1"),
        (Self::Text2, "tx2"),
        (Self::Background2, "bg2"),
        (Self::Accent1, "accent1"),
        (Self::Accent2, "accent2"),
        (Self::Accent3, "accent3"),
        (Self::Accent4, "accent4"),
        (Self::Accent5, "accent5"),
        (Self::Accent6, "accent6"),
        (Self::Link, "hlink"),
        (Self::VisitedLink, "folHlink"),
        (Self::Dark1, "dk1"),
        (Self::Light1, "lt1"),
        (Self::Dark2, "dk2"),
        (Self::Light2, "lt2"),
    ];

    /// Имя в файле.
    pub fn name(self) -> &'static str {
        let mut all = Self::NAMES.iter();
        all.find(|(slot, _)| *slot == self)
            .map_or("tx1", |(_, name)| name)
    }

    pub fn parse(name: &str) -> Option<Self> {
        let mut all = Self::NAMES.iter();
        all.find(|(_, known)| *known == name).map(|(slot, _)| *slot)
    }

    /// Номер цвета в теме: `dk1`, `lt1`, `dk2`, `lt2`, шесть акцентов, ссылки.
    fn index(self) -> usize {
        match self {
            Self::Text1 | Self::Dark1 => 0,
            Self::Background1 | Self::Light1 => 1,
            Self::Text2 | Self::Dark2 => 2,
            Self::Background2 | Self::Light2 => 3,
            Self::Accent1 => 4,
            Self::Accent2 => 5,
            Self::Accent3 => 6,
            Self::Accent4 => 7,
            Self::Accent5 => 8,
            Self::Accent6 => 9,
            Self::Link => 10,
            Self::VisitedLink => 11,
        }
    }

    /// Проходит ли имя через карту образца.
    fn is_mapped(self) -> bool {
        !matches!(
            self,
            Self::Dark1 | Self::Light1 | Self::Dark2 | Self::Light2
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Base {
    Rgb([u8; 3]),
    Theme(Slot),
}

/// Поправка к цвету. Величина — в стотысячных долях, как в файле.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub kind: ColorChange,
    pub amount: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ColorChange {
    LightScale,
    LightShift,
    SaturationScale,
    SaturationShift,
    /// Сдвиг оттенка в шестидесятитысячных долях градуса.
    HueShift,
    /// Доля цвета в смеси с чёрным.
    Shade,
    /// Доля цвета в смеси с белым.
    Tint,
    Alpha,
    AlphaScale,
    AlphaShift,
}

impl ColorChange {
    const NAMES: [(ColorChange, &'static str); 10] = [
        (Self::LightScale, "lumMod"),
        (Self::LightShift, "lumOff"),
        (Self::SaturationScale, "satMod"),
        (Self::SaturationShift, "satOff"),
        (Self::HueShift, "hueOff"),
        (Self::Shade, "shade"),
        (Self::Tint, "tint"),
        (Self::Alpha, "alpha"),
        (Self::AlphaScale, "alphaMod"),
        (Self::AlphaShift, "alphaOff"),
    ];

    pub fn name(self) -> &'static str {
        let mut all = Self::NAMES.iter();
        all.find(|(kind, _)| *kind == self)
            .map_or("lumMod", |(_, name)| name)
    }

    pub fn parse(name: &str) -> Option<Self> {
        let mut all = Self::NAMES.iter();
        all.find(|(_, known)| *known == name).map(|(kind, _)| *kind)
    }
}

/// Цвет из файла или выбранный пользователем.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Color {
    pub base: Base,
    pub changes: Vec<Change>,
}

impl Color {
    pub fn rgb(color: [u8; 3]) -> Self {
        Self {
            base: Base::Rgb(color),
            changes: Vec::new(),
        }
    }

    pub fn theme(slot: Slot) -> Self {
        Self {
            base: Base::Theme(slot),
            changes: Vec::new(),
        }
    }

    pub fn with(mut self, kind: ColorChange, amount: i32) -> Self {
        self.changes.push(Change { kind, amount });
        self
    }

    /// Готовый цвет в этой теме.
    pub fn resolve(&self, theme: &Theme) -> Rgba {
        let base = match self.base {
            Base::Rgb(color) => color,
            Base::Theme(slot) => theme.color(slot),
        };
        let mut color = base.map(|part| f64::from(part) / 255.0);
        let mut alpha = 1.0;
        for change in &self.changes {
            let amount = f64::from(change.amount) / 100_000.0;
            color = match change.kind {
                ColorChange::LightScale => hsl(color, |h, s, l| (h, s, l * amount)),
                ColorChange::LightShift => hsl(color, |h, s, l| (h, s, l + amount)),
                ColorChange::SaturationScale => hsl(color, |h, s, l| (h, s * amount, l)),
                ColorChange::SaturationShift => hsl(color, |h, s, l| (h, s + amount, l)),
                ColorChange::HueShift => {
                    let turn = f64::from(change.amount) / 21_600_000.0;
                    hsl(color, |h, s, l| (h + turn, s, l))
                }
                // Смешение идёт в линейной яркости, как в Office.
                ColorChange::Shade => color.map(|part| encode(decode(part) * amount)),
                ColorChange::Tint => color.map(|part| encode(decode(part) * amount + 1.0 - amount)),
                ColorChange::Alpha => {
                    alpha = amount;
                    color
                }
                ColorChange::AlphaScale => {
                    alpha *= amount;
                    color
                }
                ColorChange::AlphaShift => {
                    alpha += amount;
                    color
                }
            };
        }
        let byte = |part: f64| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        [byte(color[0]), byte(color[1]), byte(color[2]), byte(alpha)]
    }

    /// Готовый цвет без прозрачности.
    pub fn opaque(&self, theme: &Theme) -> [u8; 3] {
        let [r, g, b, _] = self.resolve(theme);
        [r, g, b]
    }
}

impl From<[u8; 3]> for Color {
    fn from(color: [u8; 3]) -> Self {
        Self::rgb(color)
    }
}

fn decode(part: f64) -> f64 {
    if part <= 0.040_45 {
        part / 12.92
    } else {
        ((part + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(part: f64) -> f64 {
    let part = part.clamp(0.0, 1.0);
    if part <= 0.003_130_8 {
        part * 12.92
    } else {
        1.055 * part.powf(1.0 / 2.4) - 0.055
    }
}

/// Меняет оттенок, насыщенность и светлоту.
fn hsl(color: [f64; 3], change: impl Fn(f64, f64, f64) -> (f64, f64, f64)) -> [f64; 3] {
    let [r, g, b] = color;
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let light = (max + min) / 2.0;
    let spread = max - min;
    let (hue, saturation) = if spread == 0.0 {
        (0.0, 0.0)
    } else {
        let saturation = if light > 0.5 {
            spread / (2.0 - max - min)
        } else {
            spread / (max + min)
        };
        let hue = if max == r {
            (g - b) / spread + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        (hue / 6.0, saturation)
    };
    let (hue, saturation, light) = change(hue, saturation, light);
    let (saturation, light) = (saturation.clamp(0.0, 1.0), light.clamp(0.0, 1.0));
    let high = if light < 0.5 {
        light * (1.0 + saturation)
    } else {
        light + saturation - light * saturation
    };
    let low = 2.0 * light - high;
    let part = |shift: f64| {
        let hue = (hue + shift).rem_euclid(1.0);
        if hue < 1.0 / 6.0 {
            low + (high - low) * 6.0 * hue
        } else if hue < 0.5 {
            high
        } else if hue < 2.0 / 3.0 {
            low + (high - low) * (2.0 / 3.0 - hue) * 6.0
        } else {
            low
        }
    };
    [part(1.0 / 3.0), part(0.0), part(-1.0 / 3.0)]
}

/// Цвета и шрифты темы вместе с картой образца.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Theme {
    pub name: String,
    /// `dk1`, `lt1`, `dk2`, `lt2`, `accent1`–`accent6`, `hlink`, `folHlink`.
    pub colors: [[u8; 3]; 12],
    /// Куда карта образца направляет каждое имя.
    pub map: [u8; 12],
    /// Шрифт заголовков.
    pub major: String,
    /// Шрифт текста.
    pub minor: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: String::new(),
            colors: [
                [0x00, 0x00, 0x00],
                [0xFF, 0xFF, 0xFF],
                [0x44, 0x54, 0x6A],
                [0xE7, 0xE6, 0xE6],
                [0x44, 0x72, 0xC4],
                [0xED, 0x7D, 0x31],
                [0xA5, 0xA5, 0xA5],
                [0xFF, 0xC0, 0x00],
                [0x5B, 0x9B, 0xD5],
                [0x70, 0xAD, 0x47],
                [0x05, 0x63, 0xC1],
                [0x95, 0x4F, 0x72],
            ],
            map: Self::STRAIGHT,
            major: String::new(),
            minor: String::new(),
        }
    }
}

impl Theme {
    /// Карта, которая ничего не переставляет.
    pub const STRAIGHT: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

    pub fn color(&self, slot: Slot) -> [u8; 3] {
        let index = slot.index();
        let index = match slot.is_mapped() {
            true => usize::from(self.map[index]),
            false => index,
        };
        self.colors.get(index).copied().unwrap_or_default()
    }

    /// Имя шрифта. Записи `+mj-lt` и `+mn-lt` означают шрифты темы.
    pub fn font<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        let found = match name.strip_prefix('+') {
            Some(theme) if theme.starts_with("mj") => &self.major,
            Some(_) => &self.minor,
            None => name,
        };
        Some(found).filter(|name| !name.is_empty())
    }

    /// Номер цвета темы по имени в файле.
    pub fn index(name: &str) -> Option<u8> {
        const NAMES: [&str; 12] = [
            "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        let found = NAMES.iter().position(|known| *known == name)?;
        Some(found as u8)
    }

    /// Номер строки карты по имени её атрибута.
    pub fn mapped(name: &str) -> Option<usize> {
        let slot = Slot::parse(name).filter(|slot| slot.is_mapped())?;
        Some(slot.index())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_follow_the_theme_and_the_map() {
        let mut theme = Theme::default();
        let accent = Color::theme(Slot::Accent1)
            .with(ColorChange::LightScale, 40_000)
            .with(ColorChange::LightShift, 60_000);
        assert_eq!(accent.resolve(&theme), [0xB4, 0xC7, 0xE7, 255]);
        theme.colors[4] = [0, 0, 0];
        assert_eq!(accent.opaque(&theme), [153, 153, 153]);
        // Образец с тёмным фоном меняет местами текст и фон.
        theme.map = [1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11];
        assert_eq!(Color::theme(Slot::Text1).opaque(&theme), [255, 255, 255]);
        assert_eq!(Color::theme(Slot::Dark1).opaque(&theme), [0, 0, 0]);
    }

    #[test]
    fn shade_and_tint_mix_light_not_numbers() {
        let theme = Theme::default();
        let grey = |kind, amount| {
            let color = Color::rgb([255, 255, 255]).with(kind, amount);
            color.opaque(&theme)[0]
        };
        // Половина света — это 188, а не 128.
        assert_eq!(grey(ColorChange::Shade, 50_000), 188);
        let black = Color::rgb([0, 0, 0]).with(ColorChange::Tint, 50_000);
        assert_eq!(black.opaque(&theme), [188, 188, 188]);
        let half = Color::rgb([10, 20, 30]).with(ColorChange::Alpha, 50_000);
        assert_eq!(half.resolve(&theme), [10, 20, 30, 128]);
    }

    #[test]
    fn theme_fonts_are_found_by_reference() {
        let theme = Theme {
            major: "Georgia".into(),
            minor: "Verdana".into(),
            ..Theme::default()
        };
        assert_eq!(theme.font("+mj-lt"), Some("Georgia"));
        assert_eq!(theme.font("+mn-ea"), Some("Verdana"));
        assert_eq!(theme.font("Arial"), Some("Arial"));
        assert_eq!(theme.font(""), None);
    }
}
