//! Итоги групп: какими функциями они посчитаны и где стоят.

use super::{LineKind, PivotField, PivotLine, PivotTable, PivotTotal};

/// Чем посчитана строка или столбец.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Measure {
    /// Заголовок группы без чисел.
    Nothing,
    /// Функцией самого значения.
    Usual,
    /// Своей функцией итога группы.
    Own(PivotTotal),
}

impl Measure {
    /// Функция ячейки на пересечении. Разные функции строки и столбца вместе
    /// не считаются, `None` — ячейка пуста.
    pub fn cross(self, other: Self) -> Option<Option<PivotTotal>> {
        match (self, other) {
            (Self::Nothing, _) | (_, Self::Nothing) => None,
            (Self::Own(own), Self::Own(other)) if own != other => None,
            (Self::Own(own), _) | (_, Self::Own(own)) => Some(Some(own)),
            (Self::Usual, Self::Usual) => Some(None),
        }
    }
}

impl PivotField {
    /// Итоги под группой или справа от неё. `has_header` — у группы есть
    /// строка заголовка, единственный итог стоит в ней.
    pub(super) fn totals_after(&self, has_header: bool) -> Vec<Option<PivotTotal>> {
        match (self.has_subtotal, self.subtotals.as_slice()) {
            (false, _) => Vec::new(),
            (true, [] | [_]) if has_header => Vec::new(),
            (true, []) => vec![None],
            (true, own) => own.iter().copied().map(Some).collect(),
        }
    }

    /// Ставит свои функции итогов в том порядке, в каком их показывает Excel.
    pub(super) fn set_subtotals(&mut self, totals: &[PivotTotal]) {
        let all = PivotTotal::ALL.into_iter();
        self.subtotals = all.filter(|total| totals.contains(total)).collect();
        self.has_subtotal |= !totals.is_empty();
    }
}

impl PivotTable {
    pub(super) fn measure(&self, axis: &[usize], line: &PivotLine) -> Measure {
        if line.is_title {
            return Measure::Nothing;
        }
        if let Some(total) = line.total {
            return Measure::Own(total);
        }
        let depth = line.path.len().checked_sub(1);
        let own = depth.and_then(|depth| {
            let field = self.fields.get(*axis.get(depth)?)?;
            Some((field, field.items.get(line.path[depth])?))
        });
        let Some((field, item)) = own else {
            return Measure::Usual;
        };
        let is_header =
            line.kind == LineKind::Item && line.path.len() < axis.len() && !item.is_collapsed;
        match (field.has_subtotal, field.subtotals.as_slice()) {
            _ if !is_header => Measure::Usual,
            _ if field.subtotal_below => Measure::Nothing,
            (true, []) => Measure::Usual,
            (true, [only]) => Measure::Own(*only),
            _ => Measure::Nothing,
        }
    }
}
