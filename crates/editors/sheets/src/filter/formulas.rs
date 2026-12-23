//! Для отбора проверяем формулы на отдельном наборе исходных чисел.
//! Сохранённый в XLSX ответ не доказывает правильность расчёта. Полный
//! пересчёт книги при открытии затронул бы и чужие формулы.

use crate::{EditError, Workbook};
use ro_calc::syntax::{BinaryOp, Expr};
use ro_calc::{
    Book, CalculationMode, CalculationState, Cell, CellKey, Formula, FormulaKind, Range, SheetId,
    Value, ValueSource,
};
use ro_i18n::Phrase;
use std::collections::BTreeSet;

const FORMULA: Phrase = Phrase::new(
    "формулу в столбце отбора. Нужна простая формула по числам этого диапазона в автоматическом режиме",
    "a filter formula. Use a simple formula over numbers within the range in automatic mode",
);
const STALE: Phrase = Phrase::new(
    "неподтверждённый результат формулы. Пересчитайте всю книгу перед отбором",
    "an unverified formula result. Recalculate the entire workbook before filtering",
);

/// Не разрешаем имена, косвенные ссылки и функции, которые могут
/// измениться от скрытия строк или следующего пересчёта.
fn stable(formula: &Formula) -> bool {
    if formula.source.len() > 1024 || matches!(formula.kind, FormulaKind::Array { .. }) {
        return false;
    }
    let mut valid = true;
    formula.expr.visit(&mut |expr| {
        valid &= match expr {
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Unary(..)
            | Expr::Percent(_)
            | Expr::Paren(_) => true,
            Expr::Reference(r) => r.sheets.is_none(),
            Expr::Binary(op, ..) => !matches!(
                op,
                BinaryOp::Range | BinaryOp::Intersection | BinaryOp::Union | BinaryOp::Concat
            ),
            Expr::Call(name, _) => matches!(
                name.as_str(),
                "DATE"
                    | "TIME"
                    | "YEAR"
                    | "MONTH"
                    | "DAY"
                    | "HOUR"
                    | "MINUTE"
                    | "SECOND"
                    | "SUM"
                    | "MIN"
                    | "MAX"
                    | "AVERAGE"
                    | "COUNT"
                    | "ABS"
                    | "ROUND"
                    | "ROUNDUP"
                    | "ROUNDDOWN"
                    | "IF"
            ),
            _ => false,
        };
    });
    valid
}

#[derive(Default)]
pub(super) struct Verification {
    scratch: Book,
    sheet: Option<SheetId>,
    keys: Vec<CellKey>,
    inputs: u64,
    protected: BTreeSet<Cell>,
}

impl Verification {
    pub(super) fn include(
        &mut self,
        model: &Workbook,
        key: CellKey,
        range: Range,
    ) -> Result<(), EditError> {
        let book = &model.book;
        if book.formula(key).is_none() {
            return Ok(());
        }
        if book.settings.mode != CalculationMode::Automatic {
            return Err(EditError::Locked(FORMULA));
        }
        let sheet = match self.sheet {
            Some(id) => id,
            None => {
                self.scratch.environment = book.environment.clone();
                self.scratch.settings = book.settings;
                let id = self.scratch.add_sheet("Data")?;
                self.sheet = Some(id);
                id
            }
        };
        // Обходим зависимости без рекурсии. При выходе из вершины все
        // источники уже скопированы. Общие ветви проверяем только один раз.
        let mut pending = vec![(key, false)];
        let mut visiting = BTreeSet::new();
        while let Some((current, leaving)) = pending.pop() {
            let dest = CellKey::new(sheet, current.cell);
            if self.scratch.formula(dest).is_some() {
                continue;
            }
            let Some(formula) = book.formula(current) else {
                return Err(EditError::Locked(FORMULA));
            };
            if leaving {
                visiting.remove(&current);
                self.scratch.set_formula(dest, formula.clone())?;
                self.keys.push(current);
                continue;
            }
            if !visiting.insert(current) || book.spill_range(current).is_some() || !stable(formula)
            {
                return Err(EditError::Locked(FORMULA));
            }
            pending.push((current, true));
            for area in book.precedents_of(current) {
                let input = area.range;
                if area.sheet != key.sheet
                    || !range.contains(input.start)
                    || !range.contains(input.end)
                {
                    return Err(EditError::Locked(FORMULA));
                }
                self.inputs += u64::from(input.rows()) * u64::from(input.columns());
                if self.inputs > crate::commands::MAX_CELLS {
                    return Err(EditError::TooManyCells(range));
                }
                for cell in input.cells() {
                    let source = CellKey::new(key.sheet, cell);
                    let view = book.view(source);
                    if view.state != CalculationState::Current
                        || view.spilled_from.is_some()
                        || !matches!(view.value, Value::Number(_))
                    {
                        return Err(EditError::Locked(FORMULA));
                    }
                    self.protected.insert(cell);
                    if view.formula.is_some() {
                        pending.push((source, false));
                    } else if view.source == ValueSource::Input {
                        self.scratch
                            .set_value(CellKey::new(sheet, cell), view.value)?;
                    } else {
                        return Err(EditError::Locked(FORMULA));
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn verify(mut self, model: &Workbook) -> Result<BTreeSet<Cell>, EditError> {
        let Some(sheet) = self.sheet else {
            return Ok(self.protected);
        };
        self.scratch.calculate_all();
        for key in self.keys {
            let target = CellKey::new(sheet, key.cell);
            let fresh = self.scratch.view(target);
            if fresh.source != ValueSource::Computed
                || fresh.state != CalculationState::Current
                || self.scratch.spill_range(target).is_some()
                || fresh.value != model.book.value(key)
            {
                return Err(EditError::Locked(STALE));
            }
        }
        Ok(self.protected)
    }
}
