//! Временный вид фигуры во время показа: сдвиг, размер, поворот, прозрачность.

use std::collections::HashMap;
use std::ops::Range;

use egui::{Rect, Vec2, pos2, vec2};
use ro_motion::{Area, Look, State, Tint};

use crate::film::Still;

/// Символы абзаца и их вид. `None` — их сейчас не видно.
pub(crate) type Piece = (Range<usize>, Option<Pose>);

/// Что анимация делает с фигурой в этот миг. По умолчанию — ничего.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pose {
    pub opacity: f32,
    /// Сдвиг в долях слайда.
    pub shift: Vec2,
    pub scale: Vec2,
    /// Поворот в градусах.
    pub turn: f32,
    /// Видимые части рамки в долях её размера. Без них видна вся фигура.
    pub parts: Option<Vec<Area>>,
    /// Фигура не выходит за свою исходную рамку.
    pub is_framed: bool,
    pub fill: Tint,
    pub line: Tint,
    pub text: Tint,
    /// Вид фона фигуры отдельно от текста. Внутреннее `None` — фон скрыт.
    pub background: Option<Option<Box<Pose>>>,
    /// Вид отдельных абзацев. Внутреннее `None` — абзац скрыт.
    pub paragraphs: HashMap<usize, Option<Pose>>,
    /// Слова или буквы абзацев, пока они движутся по очереди.
    pub pieces: HashMap<usize, Vec<Piece>>,
    /// Кадр видео вместо заставки.
    pub film: Option<Still>,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            shift: Vec2::ZERO,
            scale: Vec2::splat(1.0),
            turn: 0.0,
            parts: None,
            is_framed: false,
            fill: None,
            line: None,
            text: None,
            background: None,
            paragraphs: HashMap::new(),
            pieces: HashMap::new(),
            film: None,
        }
    }
}

impl Pose {
    pub fn faded(opacity: f32) -> Self {
        Self {
            opacity,
            ..Self::default()
        }
    }

    /// Вид из состояния анимации. `None` — фигура скрыта.
    fn of(state: &State) -> Option<Self> {
        if !state.is_visible || state.opacity <= 0.0 {
            return None;
        }
        let parts = state.areas();
        if parts.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        let (base, now) = (&state.base, &state.place);
        // У линии высота бывает нулевой, тогда растягивать нечего.
        let ratio = |now: f64, base: f64| match base.abs() > 1e-9 {
            true => (now / base) as f32,
            false => 1.0,
        };
        Some(Self {
            opacity: state.opacity as f32,
            shift: vec2((now.x - base.x) as f32, (now.y - base.y) as f32),
            scale: vec2(ratio(now.width, base.width), ratio(now.height, base.height)),
            turn: state.turn as f32,
            parts,
            is_framed: state.is_framed,
            fill: state.fill.clone(),
            line: state.line.clone(),
            text: state.text.clone(),
            ..Self::default()
        })
    }

    pub fn from_look(look: &Look) -> Option<Self> {
        let own = Self::of(&look.whole)?;
        let background = look.background.as_ref();
        let paragraphs = look.paragraphs.iter();
        // Вставшие на место буквы рисуются обычной строкой.
        let pieces = look.pieces.iter();
        let pieces = pieces.filter(|(_, own)| own.iter().any(|piece| !piece.state.is_rest()));
        let pieces = pieces.map(|(index, own)| {
            let own = own.iter();
            let own = own.map(|piece| (piece.range.clone(), Self::of(&piece.state)));
            (*index as usize, own.collect())
        });
        Some(Self {
            pieces: pieces.collect(),
            background: background.map(|state| Self::of(state).map(Box::new)),
            paragraphs: paragraphs
                .map(|(index, state)| (*index as usize, Self::of(state)))
                .collect(),
            ..own
        })
    }

    /// Меняет ли поза место или вид. Обычная фигура рисуется без пересчётов.
    pub fn is_plain(&self) -> bool {
        self.shift == Vec2::ZERO && self.scale == Vec2::splat(1.0) && self.turn == 0.0
    }

    /// Рамки, за которыми фигуры не видно. `None` — ограничений нет.
    pub fn clips(&self, home: Rect, now: Rect) -> Option<Vec<Rect>> {
        let parts = match &self.parts {
            Some(parts) => parts.iter().map(|area| spread(now, area)).collect(),
            None if self.is_framed => vec![Rect::EVERYTHING],
            None => return None,
        };
        let parts: Vec<Rect> = parts;
        Some(match self.is_framed {
            true => parts.into_iter().map(|part| part.intersect(home)).collect(),
            false => parts,
        })
    }
}

/// Часть рамки на экране. Крайние части захватывают тень и толщину контура,
/// которые выступают за рамку.
fn spread(rect: Rect, area: &Area) -> Rect {
    let far = rect.size().max_elem() + 64.0;
    let at = |share: f64, from: f32, to: f32| from + (to - from) * share as f32;
    let low = |share: f64, value: f32| if share <= 0.0 { value - far } else { value };
    let high = |share: f64, value: f32| if share >= 1.0 { value + far } else { value };
    Rect::from_min_max(
        pos2(
            low(area.left, at(area.left, rect.left(), rect.right())),
            low(area.top, at(area.top, rect.top(), rect.bottom())),
        ),
        pos2(
            high(area.right, at(area.right, rect.left(), rect.right())),
            high(area.bottom, at(area.bottom, rect.top(), rect.bottom())),
        ),
    )
}
