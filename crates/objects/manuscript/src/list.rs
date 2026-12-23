//! Списки.

use crate::TextLook;

/// Чем отмечен пункт.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Marker {
    #[default]
    Bullet,
    Decimal,
    /// `01`, `02`.
    PaddedDecimal,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    RussianLower,
    RussianUpper,
    /// Пункт без знака.
    None,
}

impl Marker {
    /// Вид нумерации по номеру Office. Незнакомый заменяется обычными числами.
    pub fn of_number(number: i32) -> Self {
        match number {
            1 => Self::UpperRoman,
            2 => Self::LowerRoman,
            3 => Self::UpperLetter,
            4 => Self::LowerLetter,
            22 => Self::PaddedDecimal,
            23 => Self::Bullet,
            58 => Self::RussianLower,
            59 => Self::RussianUpper,
            255 => Self::None,
            _ => Self::Decimal,
        }
    }

    /// Номер Office: обратное к [`Self::of_number`].
    pub fn number(self) -> u8 {
        match self {
            Self::Decimal => 0,
            Self::UpperRoman => 1,
            Self::LowerRoman => 2,
            Self::UpperLetter => 3,
            Self::LowerLetter => 4,
            Self::PaddedDecimal => 22,
            Self::Bullet => 23,
            Self::RussianLower => 58,
            Self::RussianUpper => 59,
            Self::None => 255,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Level {
    pub marker: Marker,
    /// Текст отметки. `%1` — номер первого уровня. У маркированного уровня —
    /// сам знак.
    pub text: String,
    pub start: u32,
    pub start_indent: i32,
    pub first_indent: i32,
    pub look: TextLook,
}

/// Список со всеми уровнями, не больше девяти.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct List {
    pub levels: Vec<Level>,
}

impl List {
    pub const LEVELS: u8 = 9;

    /// Обычный список, как по кнопке панели.
    pub fn simple(is_numbered: bool) -> Self {
        let levels = (0..Self::LEVELS).map(|level| {
            let place = usize::from(level);
            let (marker, text) = match is_numbered {
                true => (
                    [Marker::Decimal, Marker::LowerLetter, Marker::LowerRoman][place % 3],
                    format!("%{}.", level + 1),
                ),
                false => (Marker::Bullet, ["•", "◦", "▪"][place % 3].to_owned()),
            };
            Level {
                marker,
                text,
                start: 1,
                start_indent: 720 * (i32::from(level) + 1),
                first_indent: -360,
                look: TextLook::default(),
            }
        });
        Self {
            levels: levels.collect(),
        }
    }
}
