//! Оформление букв из стилей символов и абзацев.

use crate::file::Message;
use crate::fonts::{self, Face};
use crate::paint::Ink;
use crate::style::{Style, switched};

/// Где у стиля лежат свойства букв.
const CHARACTER: u64 = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    None,
    Single,
    Double,
    Wave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caps {
    None,
    All,
    Small,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Normal,
    Above,
    Below,
}

/// Известные свойства букв. Чего здесь нет, того не задал ни один стиль.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Letters {
    pub font: Option<String>,
    /// Кегль в пунктах.
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<Underline>,
    pub strike: Option<bool>,
    pub script: Option<Script>,
    pub caps: Option<Caps>,
    pub color: Option<Ink>,
    pub background: Option<Option<Ink>>,
    /// Сдвиг над строкой в пунктах.
    pub raise: Option<f64>,
    /// Разрядка в долях кегля.
    pub tracking: Option<f64>,
    pub language: Option<String>,
}

impl Letters {
    /// Свойства одного стиля.
    pub fn read(own: Message) -> Self {
        let face = own.text(5).map(|name| fonts::face(&name));
        let (font, heavy, slanted) = match face {
            Some(Face {
                family,
                bold,
                italic,
            }) => (Some(family), Some(bold), Some(italic)),
            None => (None, None, None),
        };
        // Признак поверх начертания: имя шрифта говорит о своём.
        let either = |own: Option<bool>, face: Option<bool>| match (own, face) {
            (Some(own), Some(face)) => Some(own || face),
            (own, face) => own.or(face),
        };
        Self {
            font,
            size: own.float(3).filter(|size| (0.5..=4000.0).contains(size)),
            bold: either(own.flag(1), heavy),
            italic: either(own.flag(2), slanted),
            underline: own.number(11).map(|kind| match kind {
                0 => Underline::None,
                2 => Underline::Double,
                3 => Underline::Wave,
                _ => Underline::Single,
            }),
            strike: own.number(12).map(|kind| kind != 0),
            script: own.number(10).map(|kind| match kind {
                1 => Script::Above,
                2 => Script::Below,
                _ => Script::Normal,
            }),
            caps: own.number(13).map(|kind| match kind {
                1 => Caps::All,
                2 => Caps::Small,
                _ => Caps::None,
            }),
            color: own.message(7).and_then(Ink::read),
            background: switched(own, 25, |own| own.message(26).and_then(Ink::read))
                .map(|ink| ink.filter(|ink| !ink.is_clear())),
            raise: own.float(14),
            tracking: own.float(27),
            language: own.text(9).filter(|name| name.len() > 1),
        }
    }

    /// Накладывает свойства на базовые: заданные здесь важнее.
    pub fn over(self, base: Self) -> Self {
        Self {
            font: self.font.or(base.font),
            size: self.size.or(base.size),
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            underline: self.underline.or(base.underline),
            strike: self.strike.or(base.strike),
            script: self.script.or(base.script),
            caps: self.caps.or(base.caps),
            color: self.color.or(base.color),
            background: self.background.or(base.background),
            raise: self.raise.or(base.raise),
            tracking: self.tracking.or(base.tracking),
            language: self.language.or(base.language),
        }
    }

    /// Свойства стиля вместе с предками.
    pub fn of(style: &Style) -> Self {
        let steps = style.steps().iter();
        steps.fold(Self::default(), |own, step| {
            own.over(Self::step(step.message))
        })
    }

    /// Свойства одного стиля из цепочки.
    pub fn step(style: Message) -> Self {
        style.message(CHARACTER).map(Self::read).unwrap_or_default()
    }
}
