//! Встроенные стили таблиц Excel. В файле хранится только имя стиля, поэтому
//! вид строится по цветам темы книги.

use std::borrow::Cow;

use ro_calc::{Cell, CellKey, Table};
use ro_i18n::Language;

use super::{SheetTable, TableLook};
use crate::{BorderLine, CellBorder, CellBorders, CellFormat, RuleFormat, Workbook};

/// Цвета темы, из которых составлены стили.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    pub dark: [u8; 3],
    pub light: [u8; 3],
    pub accents: [[u8; 3]; 6],
}

impl Default for ThemeColors {
    /// Тема Office.
    fn default() -> Self {
        Self {
            dark: [0, 0, 0],
            light: [255, 255, 255],
            accents: [
                [0x44, 0x72, 0xC4],
                [0xED, 0x7D, 0x31],
                [0xA5, 0xA5, 0xA5],
                [0xFF, 0xC0, 0x00],
                [0x5B, 0x9B, 0xD5],
                [0x70, 0xAD, 0x47],
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Light,
    Medium,
    Dark,
}

/// Стиль из набора Excel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableStyle {
    family: Family,
    /// Номер внутри семейства, с нуля.
    index: usize,
}

const FAMILIES: [(Family, &str, usize); 3] = [
    (Family::Light, "TableStyleLight", 21),
    (Family::Medium, "TableStyleMedium", 28),
    (Family::Dark, "TableStyleDark", 11),
];

impl TableStyle {
    pub fn parse(name: &str) -> Option<Self> {
        FAMILIES.iter().find_map(|(family, stem, count)| {
            let number: usize = name.strip_prefix(stem)?.parse().ok()?;
            let index = number.checked_sub(1).filter(|index| index < count)?;
            let style = Self {
                family: *family,
                index,
            };
            // «Light01» встроенным стилем не является.
            (style.name() == name).then_some(style)
        })
    }

    pub fn all() -> impl Iterator<Item = Self> {
        FAMILIES.iter().flat_map(|(family, _, count)| {
            (0..*count).map(|index| Self {
                family: *family,
                index,
            })
        })
    }

    pub fn name(self) -> String {
        let known = FAMILIES
            .iter()
            .find(|(family, _, _)| *family == self.family);
        let stem = known.map_or("", |(_, stem, _)| stem);
        format!("{stem}{}", self.index + 1)
    }

    /// Название в списке стилей.
    pub fn title(self, language: Language) -> String {
        let family = match self.family {
            Family::Light => language.pick("Светлый", "Light"),
            Family::Medium => language.pick("Средний", "Medium"),
            Family::Dark => language.pick("Тёмный", "Dark"),
        };
        format!("{family} {}", self.index + 1)
    }

    /// Вид ячейки, которая стоит в таблице на месте `place`.
    pub fn format(self, theme: &ThemeColors, place: &Place) -> RuleFormat {
        let group = self.index / 7;
        let color = self.index % 7;
        let accent = match color {
            0 => theme.dark,
            _ => theme.accents[color - 1],
        };
        let paint = Paint {
            accent,
            // У стилей без акцента вместо бледного цвета серый.
            pale: match color {
                0 => mix(theme.light, theme.dark, 0.15),
                _ => mix(accent, theme.light, 0.8),
            },
            middle: match color {
                0 => mix(theme.light, theme.dark, 0.35),
                _ => mix(accent, theme.light, 0.6),
            },
            line: match color {
                0 => theme.dark,
                _ => mix(accent, theme.light, 0.4),
            },
            theme: *theme,
        };
        match (self.family, group) {
            (Family::Light, 0) => paint.light_lines(place),
            (Family::Light, 1) => paint.light_box(place),
            (Family::Light, _) => paint.light_grid(place),
            (Family::Medium, 0) => paint.medium_lines(place),
            (Family::Medium, 1) => paint.medium_blocks(place),
            (Family::Medium, 2) => paint.medium_contrast(place),
            (Family::Medium, _) => paint.medium_grid(place),
            (Family::Dark, 0) => paint.dark(place, color == 0),
            (Family::Dark, _) => paint.dark_pairs(place, self.index - 7),
        }
    }
}

/// Место ячейки в таблице с учётом включённых флажков.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub is_header: bool,
    pub is_total: bool,
    /// Выделенный первый или последний столбец.
    pub is_strong: bool,
    /// Нечётная строка или столбец при включённом чередовании.
    pub is_striped: bool,
    pub is_left: bool,
    pub is_right: bool,
    pub is_top: bool,
    pub is_bottom: bool,
}

impl Place {
    fn new(table: &Table, look: &TableLook, cell: Cell) -> Self {
        let range = table.range;
        let is_header = table.has_header && cell.row == range.start.row;
        let is_total = table.has_totals && cell.row == range.end.row;
        let is_left = cell.column == range.start.column;
        let is_right = cell.column == range.end.column;
        let is_data = !is_header && !is_total;
        let first = range.start.row + u32::from(table.has_header);
        let is_odd = |from: u32, at: u32| at.saturating_sub(from).is_multiple_of(2);
        Self {
            is_header,
            is_total,
            is_strong: look.first_column && is_left || look.last_column && is_right,
            is_striped: is_data
                && (look.banded_rows && is_odd(first, cell.row)
                    || look.banded_columns && is_odd(range.start.column, cell.column)),
            is_left,
            is_right,
            is_top: cell.row == range.start.row,
            is_bottom: cell.row == range.end.row,
        }
    }
}

/// Смешивает цвет с другим: ноль оставляет первый.
pub(crate) fn mix(color: [u8; 3], other: [u8; 3], share: f64) -> [u8; 3] {
    let part = |index: usize| {
        let (from, to) = (f64::from(color[index]), f64::from(other[index]));
        (from + (to - from) * share).round() as u8
    };
    [part(0), part(1), part(2)]
}

pub(crate) fn line(line: BorderLine, color: [u8; 3]) -> Option<CellBorder> {
    Some(CellBorder {
        line,
        color: Some(color),
    })
}

struct Paint {
    accent: [u8; 3],
    pale: [u8; 3],
    middle: [u8; 3],
    line: [u8; 3],
    theme: ThemeColors,
}

impl Paint {
    /// Рамка вокруг таблицы.
    fn outline(&self, place: &Place, color: [u8; 3]) -> CellBorders {
        let side = |is_edge: bool| is_edge.then(|| line(BorderLine::Thin, color)).flatten();
        [
            side(place.is_left),
            side(place.is_right),
            side(place.is_top),
            side(place.is_bottom),
        ]
    }

    /// Сетка: у соседних ячеек общая линия, поэтому хватает верхней и левой.
    fn grid(&self, place: &Place, color: [u8; 3]) -> CellBorders {
        let thin = line(BorderLine::Thin, color);
        let [_, right, _, bottom] = self.outline(place, color);
        [thin, right, thin, bottom]
    }

    fn bold(place: &Place) -> Option<bool> {
        (place.is_header || place.is_total || place.is_strong).then_some(true)
    }

    fn light_lines(&self, place: &Place) -> RuleFormat {
        let edge = line(BorderLine::Thin, self.accent);
        let is_under_header = place.is_header;
        RuleFormat {
            bold: Self::bold(place),
            fill: place.is_striped.then_some(self.pale),
            borders: [
                None,
                None,
                edge.filter(|_| place.is_top || place.is_total),
                edge.filter(|_| place.is_bottom || is_under_header),
            ],
            ..RuleFormat::default()
        }
    }

    fn light_box(&self, place: &Place) -> RuleFormat {
        let mut borders = self.outline(place, self.accent);
        if place.is_striped {
            borders[2] = line(BorderLine::Thin, self.accent);
            borders[3] = line(BorderLine::Thin, self.accent);
        }
        if place.is_total {
            borders[2] = line(BorderLine::Double, self.accent);
        }
        RuleFormat {
            bold: Self::bold(place),
            fill: place.is_header.then_some(self.accent),
            color: place.is_header.then_some(self.theme.light),
            borders,
            ..RuleFormat::default()
        }
    }

    fn light_grid(&self, place: &Place) -> RuleFormat {
        let mut borders = self.grid(place, self.accent);
        if place.is_header {
            borders[3] = line(BorderLine::Medium, self.accent);
        }
        if place.is_total {
            borders[2] = line(BorderLine::Double, self.accent);
        }
        RuleFormat {
            bold: Self::bold(place),
            fill: place.is_striped.then_some(self.pale),
            borders,
            ..RuleFormat::default()
        }
    }

    fn medium_lines(&self, place: &Place) -> RuleFormat {
        let mut borders = self.outline(place, self.line);
        borders[2] = line(BorderLine::Thin, self.line);
        if place.is_total {
            borders[2] = line(BorderLine::Double, self.accent);
        }
        let fill = match place {
            Place {
                is_header: true, ..
            } => Some(self.accent),
            Place {
                is_striped: true, ..
            } => Some(self.pale),
            _ => None,
        };
        RuleFormat {
            bold: Self::bold(place),
            fill,
            color: place.is_header.then_some(self.theme.light),
            borders,
            ..RuleFormat::default()
        }
    }

    fn medium_blocks(&self, place: &Place) -> RuleFormat {
        let is_accent = place.is_header || place.is_total || place.is_strong;
        let light = self.theme.light;
        let mut borders = self.grid(place, light);
        if place.is_header {
            borders[3] = line(BorderLine::Thick, light);
        }
        if place.is_total {
            borders[2] = line(BorderLine::Thick, light);
        }
        RuleFormat {
            bold: Self::bold(place),
            fill: Some(match (is_accent, place.is_striped) {
                (true, _) => self.accent,
                (false, true) => self.middle,
                (false, false) => self.pale,
            }),
            color: Some(if is_accent { light } else { self.theme.dark }),
            borders,
            ..RuleFormat::default()
        }
    }

    fn medium_contrast(&self, place: &Place) -> RuleFormat {
        let dark = self.theme.dark;
        let edge = line(BorderLine::Medium, dark);
        let is_accent = place.is_header || place.is_strong && !place.is_total;
        let gray = mix(self.theme.light, dark, 0.15);
        let top = match place.is_total {
            true => line(BorderLine::Double, dark),
            false => edge.filter(|_| place.is_top),
        };
        RuleFormat {
            bold: Self::bold(place),
            fill: match (is_accent, place.is_striped) {
                (true, _) => Some(self.accent),
                (false, true) => Some(gray),
                (false, false) => None,
            },
            color: is_accent.then_some(self.theme.light),
            borders: [
                None,
                None,
                top,
                edge.filter(|_| place.is_bottom || place.is_header),
            ],
            ..RuleFormat::default()
        }
    }

    fn medium_grid(&self, place: &Place) -> RuleFormat {
        let mut borders = self.grid(place, self.line);
        if place.is_total {
            borders[2] = line(BorderLine::Medium, self.line);
        }
        RuleFormat {
            bold: Self::bold(place),
            fill: Some(match place.is_striped {
                true => self.middle,
                false => self.pale,
            }),
            color: Some(self.theme.dark),
            borders,
            ..RuleFormat::default()
        }
    }

    fn dark(&self, place: &Place, is_plain: bool) -> RuleFormat {
        let ThemeColors { dark, light, .. } = self.theme;
        let base = match is_plain {
            true => mix(dark, light, 0.45),
            false => self.accent,
        };
        let edge = line(BorderLine::Medium, light);
        let fill = match place {
            Place {
                is_header: true, ..
            } => dark,
            Place { is_total: true, .. } => mix(base, dark, 0.5),
            Place {
                is_strong: true, ..
            }
            | Place {
                is_striped: true, ..
            } => mix(base, dark, 0.25),
            _ => base,
        };
        RuleFormat {
            bold: Self::bold(place),
            fill: Some(fill),
            color: Some(light),
            borders: [
                None,
                None,
                edge.filter(|_| place.is_total),
                edge.filter(|_| place.is_header),
            ],
            ..RuleFormat::default()
        }
    }

    /// Последние четыре тёмных стиля берут два соседних акцента.
    fn dark_pairs(&self, place: &Place, index: usize) -> RuleFormat {
        let ThemeColors {
            dark,
            light,
            accents,
        } = self.theme;
        let (head, pale, middle) = match index.checked_sub(1).map(|pair| pair * 2) {
            Some(first) if first + 1 < accents.len() => (
                accents[first + 1],
                mix(accents[first], light, 0.8),
                mix(accents[first], light, 0.6),
            ),
            _ => (dark, mix(light, dark, 0.15), mix(light, dark, 0.35)),
        };
        RuleFormat {
            bold: Self::bold(place),
            fill: Some(match (place.is_header, place.is_striped) {
                (true, _) => head,
                (false, true) => middle,
                (false, false) => pale,
            }),
            color: Some(if place.is_header { light } else { dark }),
            borders: [
                None,
                None,
                line(BorderLine::Double, dark).filter(|_| place.is_total),
                None,
            ],
            ..RuleFormat::default()
        }
    }
}

impl Workbook {
    /// Что стиль таблицы или сводной добавляет к ячейке.
    pub fn table_format(&self, key: CellKey) -> Option<RuleFormat> {
        let Some(table) = self.book.table_at(key) else {
            return self.pivot_format(key);
        };
        let SheetTable { table, look } = self.with_look(table);
        let style = TableStyle::parse(look.style.as_deref()?)?;
        Some(style.format(&self.theme, &Place::new(&table, &look, key.cell)))
    }

    /// Формат ячейки вместе со стилем таблицы. Собственное оформление ячейки
    /// главнее стиля.
    pub fn styled_format(&self, key: CellKey) -> Cow<'_, CellFormat> {
        let own = self.format(key);
        let Some(style) = self.table_format(key) else {
            return Cow::Borrowed(own);
        };
        let mut output = own.clone();
        self.put_style(&style, &mut output);
        Cow::Owned(output)
    }

    pub(super) fn put_style(&self, style: &RuleFormat, format: &mut CellFormat) {
        // Цвет обычного стиля книги собственным оформлением не считается:
        // Excel записывает его каждой ячейке.
        let plain = self.formats.first().and_then(|format| format.color);
        if format.color.is_none() || format.color == plain {
            format.color = style.color.or(format.color);
        }
        format.bold |= style.bold.unwrap_or_default();
        format.fill = format.fill.or(style.fill);
        for (own, style) in format.borders.iter_mut().zip(style.borders) {
            *own = own.or(style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, TableStyle, ThemeColors};

    #[test]
    fn builtin_names_are_parsed() {
        assert_eq!(TableStyle::all().count(), 60);
        assert!(TableStyle::all().all(|own| TableStyle::parse(&own.name()) == Some(own)));
        for name in ["TableStyleLight22", "TableStyleDark0", "TableStyleMedium02"] {
            assert_eq!(TableStyle::parse(name), None, "{name}");
        }
    }

    #[test]
    fn default_style_paints_header_with_first_accent() {
        let theme = ThemeColors::default();
        let style = TableStyle::parse("TableStyleMedium2").expect("известный стиль");
        let header = Place {
            is_header: true,
            ..Place::default()
        };
        let format = style.format(&theme, &header);
        assert_eq!(format.fill, Some(theme.accents[0]));
        assert_eq!(format.color, Some(theme.light));
        assert_eq!(style.format(&theme, &Place::default()).fill, None);
    }
}
