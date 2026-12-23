//! Готовые сочетания цветов и шрифтов.

use ro_i18n::Phrase;
use ro_shapes::Theme;

/// Имя для запросов, название и цвета в порядке темы: тёмный и светлый 1,
/// тёмный и светлый 2, шесть акцентов, ссылка и открытая ссылка.
type Row = (
    &'static str,
    Phrase,
    [u32; 12],
    (&'static str, &'static str),
);

const ROWS: [Row; 8] = [
    (
        "office",
        Phrase::new("Стандартная", "Standard"),
        [
            0x000000, 0xFFFFFF, 0x44546A, 0xE7E6E6, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000,
            0x5B9BD5, 0x70AD47, 0x0563C1, 0x954F72,
        ],
        ("Calibri Light", "Calibri"),
    ),
    (
        "graphite",
        Phrase::new("Графит", "Graphite"),
        [
            0x1F2328, 0xFFFFFF, 0x3B434D, 0xEEF0F2, 0x4A5560, 0xE4572E, 0x7A8794, 0xF2A541,
            0x2E86AB, 0x5C946E, 0x1B6CA8, 0x6C4F77,
        ],
        ("Arial", "Arial"),
    ),
    (
        "ocean",
        Phrase::new("Океан", "Ocean"),
        [
            0x0B2239, 0xFFFFFF, 0x12476B, 0xE6F1F7, 0x0E6BA8, 0x16A3A3, 0xF2A65A, 0x5B8E7D,
            0x7B6FB0, 0xD1495B, 0x0E6BA8, 0x7B6FB0,
        ],
        ("Segoe UI", "Segoe UI"),
    ),
    (
        "forest",
        Phrase::new("Лес", "Forest"),
        [
            0x1C2A1E, 0xFFFFFF, 0x2F4F3A, 0xEEF3E8, 0x3A7D44, 0xC8963E, 0x7FA650, 0x8C5E3C,
            0x4F8A8B, 0xB5523B, 0x2B6E8A, 0x7A5A86,
        ],
        ("Georgia", "Calibri"),
    ),
    (
        "sunset",
        Phrase::new("Закат", "Sunset"),
        [
            0x2D1B2E, 0xFFFFFF, 0x5A2A4B, 0xFDF1EA, 0xD9483B, 0xF08A4B, 0xF2B950, 0x8E3B6E,
            0x4C6E91, 0x6A994E, 0xB23A48, 0x6B4C7A,
        ],
        ("Trebuchet MS", "Trebuchet MS"),
    ),
    (
        "paper",
        Phrase::new("Бумага", "Paper"),
        [
            0x2B2620, 0xFBF7EF, 0x5B4B3A, 0xEFE6D6, 0x8A5A2B, 0x4F6D7A, 0xB08D3E, 0x7D8C54,
            0xA6483C, 0x6B5B7B, 0x35618E, 0x7B4B6A,
        ],
        ("Georgia", "Georgia"),
    ),
    (
        "berry",
        Phrase::new("Ягода", "Berry"),
        [
            0x24142B, 0xFFFFFF, 0x4A2559, 0xF4EDF7, 0x7B2D8B, 0xE0457B, 0x3D5A98, 0xF2A33A,
            0x3BA99C, 0x9A7AA0, 0x6A3FA0, 0x8C4A6B,
        ],
        ("Verdana", "Verdana"),
    ),
    (
        "night",
        Phrase::new("Ночь", "Night"),
        [
            0xF3F5F8, 0x1B2230, 0xC9D3E3, 0x2A3447, 0x5AA9E6, 0xFF9F5A, 0x7BD389, 0xF4D35E,
            0xC492E0, 0xF2777A, 0x8AC6FF, 0xD0B3F0,
        ],
        ("Calibri Light", "Calibri"),
    ),
];

/// Все готовые темы: имя для запросов, название и сама тема.
pub fn themes() -> Vec<(&'static str, Phrase, Theme)> {
    let rows = ROWS.iter();
    rows.map(|(id, name, colors, (major, minor))| {
        let theme = Theme {
            name: name.english.to_owned(),
            colors: colors.map(|color| {
                let [_, r, g, b] = color.to_be_bytes();
                [r, g, b]
            }),
            major: (*major).to_owned(),
            minor: (*minor).to_owned(),
            ..Theme::default()
        };
        (*id, *name, theme)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Относительная яркость по WCAG 2.
    fn light(color: [u8; 3]) -> f64 {
        let part = |value: u8| {
            let share = f64::from(value) / 255.0;
            match share <= 0.040_45 {
                true => share / 12.92,
                false => ((share + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * part(color[0]) + 0.7152 * part(color[1]) + 0.0722 * part(color[2])
    }

    #[test]
    fn text_is_readable_on_the_background_of_every_theme() {
        for (id, _, theme) in themes() {
            for (ink, paper) in [(0, 1), (2, 3), (0, 3), (2, 1)] {
                let (a, b) = (light(theme.colors[ink]), light(theme.colors[paper]));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{id}: {ink} на {paper} — {ratio:.1}");
            }
        }
    }
}
