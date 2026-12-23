//! Позиции табуляции: вид выравнивания, заполнитель и наследование от стиля.

use crate::{EditError, ParagraphFormat};
use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TabKind {
    #[default]
    Left,
    Center,
    Right,
    /// Числа встают запятой или точкой на позицию.
    Decimal,
    /// Вертикальная черта. Знак табуляции на ней не останавливается.
    Bar,
    /// Отменяет позицию стиля.
    Clear,
}

impl TabKind {
    /// Виды, которые можно выбрать.
    pub const CHOICES: [Self; 5] = [
        Self::Left,
        Self::Center,
        Self::Right,
        Self::Decimal,
        Self::Bar,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Left => Phrase::new("По левому краю", "Left"),
            Self::Center => Phrase::new("По центру", "Center"),
            Self::Right => Phrase::new("По правому краю", "Right"),
            Self::Decimal => Phrase::new("По разделителю", "Decimal"),
            Self::Bar => Phrase::new("С чертой", "Bar"),
            Self::Clear => Phrase::new("Отменена", "Cleared"),
        }
    }
}

/// Чем заполнено место перед позицией.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TabLeader {
    #[default]
    None,
    Dots,
    Hyphens,
    Line,
    Heavy,
    MiddleDots,
}

impl TabLeader {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Dots,
        Self::Hyphens,
        Self::Line,
        Self::Heavy,
        Self::MiddleDots,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::None => Phrase::new("Без заполнителя", "No leader"),
            Self::Dots => Phrase::new("Точки", "Dots"),
            Self::Hyphens => Phrase::new("Дефисы", "Hyphens"),
            Self::Line => Phrase::new("Линия", "Line"),
            Self::Heavy => Phrase::new("Толстая линия", "Heavy line"),
            Self::MiddleDots => Phrase::new("Точки посередине", "Middle dots"),
        }
    }
}

/// Позиция от левого поля в двадцатых долях пункта.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TabStop {
    pub at: i32,
    pub kind: TabKind,
    pub leader: TabLeader,
}

impl TabStop {
    pub const MAX: i32 = 31680;

    pub const fn left(at: i32) -> Self {
        Self {
            at,
            kind: TabKind::Left,
            leader: TabLeader::None,
        }
    }

    fn cleared(self) -> bool {
        self.kind == TabKind::Clear
    }
}

/// Собственные позиции поверх унаследованных. Отмены сохраняются, чтобы
/// подействовать на следующий уровень.
pub(crate) fn merge(own: &[TabStop], base: &[TabStop]) -> Vec<TabStop> {
    let mut stops = own.to_vec();
    if !base.is_empty() {
        let is_new = |stop: &&TabStop| own.iter().all(|known| known.at != stop.at);
        stops.extend(base.iter().filter(is_new));
        stops.sort_unstable_by_key(|stop| stop.at);
        stops.truncate(ParagraphFormat::MAX_TABS);
    }
    stops
}

/// Что записать у абзаца, чтобы поверх стиля получился нужный набор.
pub(crate) fn own(wanted: &[TabStop], style: &[TabStop]) -> Result<Vec<TabStop>, EditError> {
    let is_ordered = wanted.windows(2).all(|pair| pair[0].at < pair[1].at);
    let is_inside = |stop: &TabStop| (1..=TabStop::MAX).contains(&stop.at) && !stop.cleared();
    if !is_ordered || !wanted.iter().all(is_inside) {
        return Err(invalid());
    }
    let mut own: Vec<TabStop> = wanted
        .iter()
        .filter(|stop| !style.contains(stop))
        .copied()
        .collect();
    let is_dropped =
        |stop: &&TabStop| !stop.cleared() && wanted.iter().all(|kept| kept.at != stop.at);
    own.extend(style.iter().filter(is_dropped).map(|stop| TabStop {
        kind: TabKind::Clear,
        ..TabStop::left(stop.at)
    }));
    own.sort_unstable_by_key(|stop| stop.at);
    if own.len().max(wanted.len()) > ParagraphFormat::MAX_TABS {
        return Err(invalid());
    }
    Ok(own)
}

fn invalid() -> EditError {
    EditError::Structure(Phrase::new(
        "Задайте до 32 позиций табуляции по возрастанию от 0,05 до 1584 пт",
        "Use up to 32 increasing tab stops from 0.05 to 1584 pt",
    ))
}

impl ParagraphFormat {
    /// Действующие позиции по возрастанию, без отменённых.
    pub fn stops(&self) -> impl Iterator<Item = TabStop> + '_ {
        self.tabs.iter().copied().filter(|stop| !stop.cleared())
    }
}
