//! Оформление символов: правки поверх стиля.

use ro_codecs::bytes::Bytes;
use ro_manuscript::{
    Edge, Revision, RevisionKind, Script, Stroke, TextLook, Underline, date, language,
};

use super::styles::Sheet;
use crate::colors::palette;
use crate::prl::Prls;

/// Служебные признаки знаков, которых нет в общем описании.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Marks {
    /// Место рисунка в потоке данных.
    pub picture: Option<u32>,
    /// Вместо рисунка записаны данные поля.
    pub is_data: bool,
    pub is_object: bool,
    /// Шрифт и код символа.
    pub symbol: Option<(u16, u16)>,
    is_inserted: bool,
    is_deleted: bool,
    /// Автор и время вставки и удаления.
    inserted: (u16, u32),
    deleted: (u16, u32),
}

impl Marks {
    pub fn revision(&self, sheet: &Sheet) -> Option<Revision> {
        let (kind, (author, packed)) = match (self.is_deleted, self.is_inserted) {
            (true, _) => (RevisionKind::Deleted, self.deleted),
            (_, true) => (RevisionKind::Inserted, self.inserted),
            _ => return None,
        };
        Some(Revision {
            kind,
            author: sheet.reviewer(author),
            date: date::from_packed(packed),
        })
    }
}

/// Точный цвет. `None` — обычный.
pub(super) fn color(input: &mut Bytes) -> Option<[u8; 3]> {
    let [red, green, blue, auto] = input.array()?;
    (auto == 0).then_some([red, green, blue])
}

/// Цвет узора: доля переднего цвета поверх заднего.
fn pattern(front: Option<[u8; 3]>, back: Option<[u8; 3]>, kind: u16) -> Option<[u8; 3]> {
    let share = match kind {
        0 => return back,
        1 => 1000,
        2 => 50,
        3 => 100,
        4 => 200,
        5 => 250,
        6 => 300,
        7 => 400,
        8 => 500,
        9 => 600,
        10 => 700,
        11 => 750,
        12 => 800,
        13 => 900,
        // Штриховка примерно наполовину закрывает фон.
        14..=25 => 350,
        _ => return back,
    };
    let (front, back) = (front.unwrap_or([0; 3]), back.unwrap_or([0xFF; 3]));
    Some(std::array::from_fn(|channel| {
        let mixed = u32::from(front[channel]) * share + u32::from(back[channel]) * (1000 - share);
        (mixed / 1000) as u8
    }))
}

/// Заливка с точными цветами.
pub(super) fn shade(input: &mut Bytes) -> Option<Option<[u8; 3]>> {
    let mut colors = [None; 2];
    for own in &mut colors {
        let mut raw = Bytes::new(input.take(4)?);
        *own = color(&mut raw);
    }
    Some(pattern(colors[0], colors[1], input.u16()?))
}

/// Заливка цветами палитры в одном слове.
pub(super) fn old_shade(input: &mut Bytes) -> Option<Option<[u8; 3]>> {
    let raw = input.u16()?;
    let index = |shift: u16| palette((raw >> shift & 0x1F) as u8);
    Some(pattern(index(0), index(5), raw >> 10))
}

fn stroke(kind: u8) -> Stroke {
    match kind {
        2 => Stroke::Thick,
        3 | 0x0A..=0x13 | 0x15 => Stroke::Double,
        6 => Stroke::Dotted,
        7..=9 | 0x16 | 0x17 => Stroke::Dashed,
        _ => Stroke::Single,
    }
}

/// Линия, которая отменяет унаследованную.
const NO_EDGE: Edge = Edge {
    stroke: Stroke::Single,
    width: 0,
    color: None,
    space: 0,
};

/// Линия с точным цветом. `None` — линия не названа.
pub(super) fn edge(input: &mut Bytes) -> Option<Option<Edge>> {
    let raw = input.take(8)?;
    let mut own = Bytes::new(raw);
    let is_empty = raw.iter().all(|byte| *byte == 0);
    let color = color(&mut Bytes::new(own.take(4)?));
    let [width, kind, space, _] = own.array()?;
    Some(match kind {
        _ if is_empty => None,
        0 | 0xFF => Some(NO_EDGE),
        _ => Some(Edge {
            stroke: stroke(kind),
            width: u16::from(width.max(2)),
            color,
            space: u16::from(space & 0x1F),
        }),
    })
}

/// Линия с цветом палитры.
pub(super) fn old_edge(input: &mut Bytes) -> Option<Option<Edge>> {
    let raw: [u8; 4] = input.array()?;
    let [width, kind, color, space] = raw;
    Some(match kind {
        _ if raw == [0; 4] => None,
        0 | 0xFF => Some(NO_EDGE),
        _ => Some(Edge {
            stroke: stroke(kind),
            width: u16::from(width.max(2)),
            color: palette(color),
            space: u16::from(space & 0x1F),
        }),
    })
}

/// Накладывает правки символов. `base` — оформление стиля: некоторые правки
/// означают «наоборот».
pub(super) fn text(
    data: &[u8],
    look: &mut TextLook,
    marks: &mut Marks,
    sheet: &Sheet,
    base: &dyn Fn(&TextLook) -> TextLook,
) {
    for (id, value) in Prls::new(data) {
        // Повреждённое значение ничего не меняет.
        let _ = one(id, value, look, marks, sheet, base);
    }
}

fn toggle(raw: u8, base: impl FnOnce() -> Option<bool>) -> Option<bool> {
    match raw {
        0 => Some(false),
        0x80 => None,
        0x81 => Some(!base().unwrap_or(false)),
        _ => Some(true),
    }
}

fn one(
    id: u16,
    mut value: Bytes,
    look: &mut TextLook,
    marks: &mut Marks,
    sheet: &Sheet,
    base: &dyn Fn(&TextLook) -> TextLook,
) -> Option<()> {
    macro_rules! switch {
        ($field:ident) => {{
            let raw = value.u8()?;
            look.$field = toggle(raw, || base(look).$field);
        }};
    }
    match id {
        0x0800 => marks.is_deleted = value.u8()? & 1 != 0,
        0x0801 => marks.is_inserted = value.u8()? & 1 != 0,
        0x4804 => marks.inserted.0 = value.u16()?,
        0x6805 => marks.inserted.1 = value.u32()?,
        0x4863 => marks.deleted.0 = value.u16()?,
        0x6864 => marks.deleted.1 = value.u32()?,
        0x6A03 => marks.picture = Some(value.u32()?),
        0x0806 => marks.is_data = value.u8()? != 0,
        0x080A | 0x0856 => marks.is_object |= value.u8()? != 0,
        0x6A09 => marks.symbol = Some((value.u16()?, value.u16()?)),
        0x4A30 => {
            // Стиль символов заменяет всё, что накопилось раньше.
            *look = TextLook {
                style: sheet.character(value.u16()?),
                ..TextLook::default()
            };
        }
        0x2A33 => {
            *look = TextLook {
                style: look.style.take(),
                ..TextLook::default()
            };
        }
        0x0835 => switch!(bold),
        0x0836 => switch!(italic),
        0x0837 => switch!(strike),
        0x2A53 => switch!(double_strike),
        0x083A => switch!(small_caps),
        0x083B => switch!(caps),
        0x083C => switch!(hidden),
        0x2A3E => {
            look.underline = Some(match value.u8()? {
                0 => Underline::None,
                2 => Underline::Words,
                3 | 0x2B => Underline::Double,
                4 | 0x14 => Underline::Dotted,
                6 => Underline::Thick,
                7 | 9 | 10 | 0x17 | 0x19 | 0x1A | 0x27 | 0x37 => Underline::Dashed,
                0x0B | 0x1B => Underline::Wave,
                _ => Underline::Single,
            });
        }
        0x2A42 => look.color = plain(palette(value.u8()?), look, base),
        0x6870 => look.color = plain(color(&mut value), look, base),
        0x2A0C => look.background = palette(value.u8()?),
        0x4866 => look.background = old_shade(&mut value)?.or(look.background),
        0xCA71 => look.background = shade(&mut value)?.or(look.background),
        0x8840 => look.spacing = Some(i32::from(value.i16()?)),
        0x4845 => look.raise = Some(i32::from(value.i16()?)),
        0x4A43 => look.half_points = Some(value.u16()?.clamp(2, 3276)),
        0x2A48 => {
            look.script = Some(match value.u8()? {
                1 => Script::Above,
                2 => Script::Below,
                _ => Script::Normal,
            });
        }
        0x4A4F => look.font = sheet.font(value.u16()?).or(look.font.take()),
        // Шрифт остальных букв обычно тот же. Он нужен, если первый не назван.
        0x4A51 if look.font.is_none() => look.font = sheet.font(value.u16()?),
        0x486D | 0x4873 => {
            let tag = language::tag(value.u16()?);
            look.language = tag.map(str::to_owned).or(look.language.take());
        }
        _ => {}
    }
    Some(())
}

/// Обычный цвет поверх цветного стиля — чёрный.
fn plain(
    own: Option<[u8; 3]>,
    look: &TextLook,
    base: &dyn Fn(&TextLook) -> TextLook,
) -> Option<[u8; 3]> {
    own.or_else(|| {
        let bare = TextLook {
            style: look.style.clone(),
            ..TextLook::default()
        };
        base(&bare).color.map(|_| [0; 3])
    })
}
