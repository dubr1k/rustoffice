//! Условное форматирование листа: правила, их проверка и показ.
//!
//! Правила хранятся по старшинству, первое важнее остальных. Формулы записаны
//! по-английски без знака равенства, как в файле, и относятся к первой ячейке
//! области.

mod commands;
mod condition;
mod describe;
mod evaluate;
mod input;
mod look;

pub use condition::{
    Bound, BoundKind, Comparison, Condition, DataBar, IconRule, IconSet, Period, ScaleStop,
    TextMatch,
};
pub use evaluate::Highlights;
pub use input::{operand, operand_text, rule_formula};
pub use look::{BarLook, IconLook, Look, RuleFormat};

use ro_calc::{Cell, Range, SheetId};

use crate::StructureChange;
use crate::references::{corner, follow_rule, shift_formulas};

/// Одно правило листа.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConditionalRule {
    pub ranges: Vec<Range>,
    pub condition: Condition,
    pub format: RuleFormat,
    /// Правила ниже на этих ячейках уже не проверяются.
    pub stops: bool,
}

impl ConditionalRule {
    pub fn new(ranges: Vec<Range>, condition: Condition) -> Self {
        Self {
            ranges,
            condition,
            format: RuleFormat::default(),
            stops: false,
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

    /// Правило, которое программа не разобрала: оно сохраняется без изменений.
    pub fn is_foreign(&self) -> bool {
        matches!(self.condition, Condition::Foreign(_))
    }

    /// То же правило на других областях. Относительные ссылки сдвигаются
    /// вместе с первой ячейкой, поэтому оставшиеся ячейки проверяются так же.
    #[must_use]
    pub fn on(mut self, ranges: Vec<Range>) -> Self {
        let (old, new) = (self.corner(), corner(&ranges));
        self.ranges = ranges;
        shift_formulas(self.condition.formulas_mut(), old, new);
        self
    }

    /// Правило после изменения структуры книги. `None`, если его области
    /// исчезли.
    pub(crate) fn follow(
        mut self,
        home: (SheetId, &str),
        change: &StructureChange,
    ) -> Option<Self> {
        let formulas = self.condition.formulas_mut();
        follow_rule(&mut self.ranges, formulas, home, change).then_some(self)
    }
}

/// Части области вне выреза.
pub(crate) fn without(area: Range, hole: Range) -> Vec<Range> {
    let Some(hole) = area.intersection(&hole) else {
        return vec![area];
    };
    let (start, end) = (area.start, area.end);
    let mut parts = Vec::new();
    let mut push = |from: Cell, to: Cell| {
        parts.push(Range {
            start: from,
            end: to,
        })
    };
    if hole.start.row > start.row {
        push(start, Cell::new(hole.start.row - 1, end.column));
    }
    if hole.start.column > start.column {
        push(
            Cell::new(hole.start.row, start.column),
            Cell::new(hole.end.row, hole.start.column - 1),
        );
    }
    if hole.end.column < end.column {
        push(
            Cell::new(hole.start.row, hole.end.column + 1),
            Cell::new(hole.end.row, end.column),
        );
    }
    if hole.end.row < end.row {
        push(Cell::new(hole.end.row + 1, start.column), end);
    }
    parts
}
