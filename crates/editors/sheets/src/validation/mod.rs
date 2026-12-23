//! Проверка данных: какие значения принимает ячейка, подсказка и сообщение.
//!
//! Формулы записаны по-английски без знака равенства, как в файле, и
//! относятся к первой ячейке области. Области разных правил не пересекаются.

mod check;
mod commands;
mod describe;
mod input;

pub use check::Choice;
pub use input::{list_source, validation_limit, validation_limit_text};

use ro_calc::{Cell, Range, SheetId};

use crate::references::{corner, follow_rule, shift_formulas};
use crate::{Comparison, StructureChange};

/// Что сравнивают с границами.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Quantity {
    Whole,
    Decimal,
    Date,
    Time,
    /// Число знаков в тексте.
    Length,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Criterion {
    /// Годится всё. Такое правило показывает только подсказку.
    Any,
    Limits {
        quantity: Quantity,
        comparison: Comparison,
        first: String,
        second: Option<String>,
    },
    /// Перечень в кавычках через запятую или формула со ссылкой на ячейки.
    List {
        source: String,
        has_arrow: bool,
    },
    Formula(String),
    /// Программа такое условие не разобрала: оно сохраняется без изменений.
    Foreign(String),
}

/// Что делать с неподходящим значением.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Severity {
    /// Не записывать.
    #[default]
    Stop,
    /// Переспросить.
    Warning,
    /// Только сообщить.
    Information,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub title: String,
    pub text: String,
}

impl Message {
    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.text.is_empty()
    }
}

/// Правило листа. Сообщения хранятся, даже когда их показ выключен.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Validation {
    pub ranges: Vec<Range>,
    pub criterion: Criterion,
    /// Пустое значение подходит всегда.
    pub skips_blank: bool,
    /// Подсказка у выделенной ячейки.
    pub prompt: Message,
    pub shows_prompt: bool,
    pub alert: Message,
    pub severity: Severity,
    /// Без сообщения принимается любое значение.
    pub shows_alert: bool,
    /// Режим ввода японских и китайских систем. Программа его только хранит.
    pub ime_mode: Option<String>,
}

impl Validation {
    pub fn new(ranges: Vec<Range>, criterion: Criterion) -> Self {
        Self {
            ranges,
            criterion,
            skips_blank: true,
            prompt: Message::default(),
            shows_prompt: true,
            alert: Message::default(),
            severity: Severity::default(),
            shows_alert: true,
            ime_mode: None,
        }
    }

    /// Ячейка, к которой относятся формулы правила.
    pub fn corner(&self) -> Cell {
        corner(&self.ranges)
    }

    pub fn contains(&self, cell: Cell) -> bool {
        self.ranges.iter().any(|range| range.contains(cell))
    }

    pub fn touches(&self, area: Range) -> bool {
        let mut ranges = self.ranges.iter();
        ranges.any(|range| range.intersection(&area).is_some())
    }

    pub fn is_foreign(&self) -> bool {
        matches!(self.criterion, Criterion::Foreign(_))
    }

    /// Есть ли у ячейки кнопка со списком.
    pub fn has_arrow(&self) -> bool {
        matches!(
            self.criterion,
            Criterion::List {
                has_arrow: true,
                ..
            }
        )
    }

    /// То же правило на других областях. Относительные ссылки сдвигаются
    /// вместе с первой ячейкой.
    #[must_use]
    pub fn on(mut self, ranges: Vec<Range>) -> Self {
        let (old, new) = (self.corner(), corner(&ranges));
        self.ranges = ranges;
        shift_formulas(self.criterion.formulas_mut(), old, new);
        self
    }

    /// Правило после изменения структуры книги. `None`, если его области
    /// исчезли.
    pub(crate) fn follow(
        mut self,
        home: (SheetId, &str),
        change: &StructureChange,
    ) -> Option<Self> {
        let formulas = self.criterion.formulas_mut();
        follow_rule(&mut self.ranges, formulas, home, change).then_some(self)
    }
}

impl Criterion {
    pub fn formulas(&self) -> Vec<&String> {
        match self {
            Self::Limits { first, second, .. } => [first].into_iter().chain(second).collect(),
            Self::List { source, .. } => vec![source],
            Self::Formula(text) => vec![text],
            Self::Any | Self::Foreign(_) => Vec::new(),
        }
    }

    fn formulas_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Limits { first, second, .. } => [first].into_iter().chain(second).collect(),
            Self::List { source, .. } => vec![source],
            Self::Formula(text) => vec![text],
            Self::Any | Self::Foreign(_) => Vec::new(),
        }
    }
}
