//! Цвета темы, палитры и прямые цвета.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{OpcError, Package, ns};

/// Порядок цветов, в котором на тему ссылаются стили книги.
const ORDER: [&str; 12] = [
    "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// Основная палитра Excel 97, номера 8–63. Номера 0–7 повторяют первые восемь.
const PALETTE: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];

#[derive(Debug, Default)]
pub struct Theme {
    colors: Vec<Option<[u8; 3]>>,
    major: Option<String>,
    minor: Option<String>,
}

fn number<T: std::str::FromStr>(tree: &XmlTree, node: NodeId, name: &str) -> Option<T> {
    tree.attribute(node, name)?.trim().parse().ok()
}

fn rgb(number: u32) -> [u8; 3] {
    let [_, red, green, blue] = number.to_be_bytes();
    [red, green, blue]
}

/// Цвет из шести или восьми шестнадцатеричных цифр. Прозрачность не нужна.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let digits = text.get(text.len().checked_sub(6)?..)?;
    u32::from_str_radix(digits, 16).ok().map(rgb)
}

impl Theme {
    /// Читает тему, на которую ссылается часть. Без темы цвета не разрешаются.
    pub fn read(package: &Package, source: &str) -> Result<Self, OpcError> {
        let tree = match package.related(source, "theme")? {
            Some(name) if package.contains(&name) => package.xml(&name)?,
            _ => return Ok(Self::default()),
        };
        let scheme = tree
            .descendants_named(tree.root(), ns::DRAWING, "clrScheme")
            .next();
        let colors = ORDER
            .iter()
            .map(|name| {
                let node = tree.child(scheme?, ns::DRAWING, name)?;
                let color = tree.elements(node).next()?;
                let value = tree
                    .attribute(color, "lastClr")
                    .or_else(|| tree.attribute(color, "val"))?;
                parse_hex(&value)
            })
            .collect();
        let font = |group: &str| {
            let root = tree.root();
            let node = tree.descendants_named(root, ns::DRAWING, group).next()?;
            let latin = tree.child(node, ns::DRAWING, "latin")?;
            let face = tree.attribute(latin, "typeface")?.into_owned();
            (!face.is_empty()).then_some(face)
        };
        Ok(Self {
            colors,
            major: font("majorFont"),
            minor: font("minorFont"),
        })
    }

    /// Тема из одних цветов с именами схемы.
    pub(crate) fn with_colors<'a>(known: impl Iterator<Item = (&'a str, [u8; 3])>) -> Self {
        let mut colors = vec![None; ORDER.len()];
        for (name, color) in known {
            if let Some(index) = ORDER.iter().position(|own| *own == name) {
                colors[index] = Some(color);
            }
        }
        Self {
            colors,
            ..Self::default()
        }
    }

    /// Имя шрифта. Записи `+mj-lt` и `+mn-lt` означают шрифты темы.
    pub fn font(&self, name: &str) -> Option<String> {
        match name.strip_prefix('+') {
            Some(theme) if theme.starts_with("mj") => self.major.clone(),
            Some(_) => self.minor.clone(),
            None => Some(name.to_owned()).filter(|name| !name.is_empty()),
        }
    }

    /// Цвет по имени в схеме темы, например `accent1`.
    pub fn named(&self, name: &str) -> Option<[u8; 3]> {
        let index = ORDER.iter().position(|known| *known == name)?;
        self.colors.get(index).copied().flatten()
    }

    /// Цвет элемента стилей книги. Автоматический цвет даёт `None`.
    pub fn color(&self, tree: &XmlTree, node: NodeId) -> Option<[u8; 3]> {
        let base = if let Some(value) = tree.attribute(node, "rgb") {
            parse_hex(&value)?
        } else if let Some(index) = number::<usize>(tree, node, "theme") {
            self.colors.get(index).copied().flatten()?
        } else {
            let index = number::<usize>(tree, node, "indexed")?;
            let index = if index < 8 { index } else { index - 8 };
            rgb(*PALETTE.get(index)?)
        };
        let tint = number::<f64>(tree, node, "tint").unwrap_or(0.0);
        Some(tinted(base, tint))
    }
}

/// Осветляет или затемняет цвет по светлоте HLS, как Excel.
pub fn tinted(color: [u8; 3], tint: f64) -> [u8; 3] {
    if tint == 0.0 {
        return color;
    }
    with_light(color, |light| {
        if tint < 0.0 {
            light * (1.0 + tint)
        } else {
            light * (1.0 - tint) + tint
        }
    })
}

/// Меняет светлоту, сохраняя оттенок и насыщенность.
pub(crate) fn with_light(color: [u8; 3], change: impl Fn(f64) -> f64) -> [u8; 3] {
    let [r, g, b] = color.map(|part| f64::from(part) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let light = (max + min) / 2.0;
    let wanted = change(light).clamp(0.0, 1.0);
    let spread = max - min;
    if spread == 0.0 {
        return [(wanted * 255.0).round() as u8; 3];
    }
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
    } / 6.0;
    let high = if wanted < 0.5 {
        wanted * (1.0 + saturation)
    } else {
        wanted + saturation - wanted * saturation
    };
    let low = 2.0 * wanted - high;
    let part = |shift: f64| {
        let hue = (hue + shift).rem_euclid(1.0);
        let value = if hue < 1.0 / 6.0 {
            low + (high - low) * 6.0 * hue
        } else if hue < 0.5 {
            high
        } else if hue < 2.0 / 3.0 {
            low + (high - low) * (2.0 / 3.0 - hue) * 6.0
        } else {
            low
        };
        (value * 255.0).round() as u8
    };
    [part(1.0 / 3.0), part(0.0), part(-1.0 / 3.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tints_like_excel() {
        assert_eq!(tinted([0, 0, 0], 0.5), [128, 128, 128]);
        assert_eq!(tinted([255, 255, 255], -0.25), [191, 191, 191]);
        assert_eq!(tinted([68, 114, 196], 0.8), [218, 227, 243]);
        assert_eq!(tinted([68, 114, 196], 0.0), [68, 114, 196]);
    }
}
