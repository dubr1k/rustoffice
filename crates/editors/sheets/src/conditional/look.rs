//! Оформление, которое правило накладывает поверх формата ячейки.

use std::borrow::Cow;

use super::IconSet;
use crate::{CellBorders, CellFormat, NumberFormat};

/// Меняются только заданные свойства.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuleFormat {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub color: Option<[u8; 3]>,
    pub fill: Option<[u8; 3]>,
    pub borders: CellBorders,
    pub number: Option<NumberFormat>,
}

impl RuleFormat {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Добавляет свойства младшего правила, которых ещё нет.
    fn fill_from(&mut self, other: &Self) {
        fn keep<T: Clone>(known: &mut Option<T>, other: &Option<T>) {
            if known.is_none() {
                known.clone_from(other);
            }
        }
        keep(&mut self.bold, &other.bold);
        keep(&mut self.italic, &other.italic);
        keep(&mut self.underline, &other.underline);
        keep(&mut self.strike, &other.strike);
        keep(&mut self.color, &other.color);
        keep(&mut self.fill, &other.fill);
        keep(&mut self.number, &other.number);
        for (known, other) in self.borders.iter_mut().zip(&other.borders) {
            keep(known, other);
        }
    }
}

/// Полоса гистограммы. Места заданы долями ширины ячейки.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLook {
    pub from: f64,
    pub to: f64,
    /// Место нуля, если среди значений есть отрицательные.
    pub axis: Option<f64>,
    pub color: [u8; 3],
    pub is_solid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconLook {
    pub set: IconSet,
    /// Номер значка, ноль у наименьших значений.
    pub index: usize,
}

/// Что условное форматирование добавило к ячейке.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub format: RuleFormat,
    pub bar: Option<BarLook>,
    pub icon: Option<IconLook>,
    /// Полоса или значок стоят вместо числа.
    pub hides_value: bool,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn add(&mut self, format: &RuleFormat) {
        self.format.fill_from(format);
    }

    /// Формат ячейки вместе с условным.
    pub fn apply<'a>(&self, format: &'a CellFormat) -> Cow<'a, CellFormat> {
        let own = &self.format;
        if own.is_empty() {
            return Cow::Borrowed(format);
        }
        let mut output = format.clone();
        output.bold = own.bold.unwrap_or(output.bold);
        output.italic = own.italic.unwrap_or(output.italic);
        output.underline = own.underline.unwrap_or(output.underline);
        output.strike = own.strike.unwrap_or(output.strike);
        output.color = own.color.or(output.color);
        output.fill = own.fill.or(output.fill);
        if let Some(number) = &own.number {
            output.number = number.clone();
        }
        for (known, own) in output.borders.iter_mut().zip(own.borders) {
            *known = own.or(*known);
        }
        Cow::Owned(output)
    }
}
