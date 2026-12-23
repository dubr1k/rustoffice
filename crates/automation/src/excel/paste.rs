//! Копирование диапазонов. Буфер у макроса свой: системный он не читает и не
//! меняет.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{CellKey, Range};
use ro_i18n::Phrase;
use ro_sheets::{CellClip, Content, Operation, SheetLine, SheetsTransaction};

use super::Excel;
use super::cells::{chosen, to_cell};
use super::thing::{Thing, Unit, Zone, moved};
use crate::given::{arranged, truth, whole};

const LABEL: Phrase = Phrase::new("Вставка", "Paste");
const EMPTY: Phrase = Phrase::new(
    "вставлять нечего: сначала скопируйте диапазон в этом же макросе",
    "there is nothing to paste: copy a range in the same macro first",
);
const MANY: Phrase = Phrase::new(
    "несколько областей сразу скопировать нельзя",
    "several areas cannot be copied at once",
);
const LARGE: Phrase = Phrase::new(
    "диапазон слишком велик для копирования",
    "the range is too large to copy",
);

/// Скопированное: снимок ячеек и место, откуда он взят.
pub(super) struct Clip {
    cells: CellClip,
    from: Zone,
    is_cut: bool,
}

/// Действие `PasteSpecial(Operation:=…)`.
fn combined(kind: i64, old: f64, new: f64) -> Option<f64> {
    Some(match kind {
        2 => old + new,
        3 => old - new,
        4 => old * new,
        5 => old / new,
        _ => return None,
    })
}

impl Excel {
    /// `Copy` и `Cut`: сразу на место или в буфер макроса.
    pub(super) fn take(
        &mut self,
        zone: &Zone,
        is_cut: bool,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let [target] = arranged(given, ["destination"])?;
        if zone.ranges.len() > 1 {
            return Err(self.unsupported(MANY));
        }
        let cells = self.book().clip(&chosen(zone, zone.first()));
        let cells = cells.ok_or_else(|| self.unsupported(LARGE))?;
        self.clip = Some(Clip {
            cells: if is_cut { cells.cut() } else { cells },
            from: zone.clone(),
            is_cut,
        });
        if let Some(Thing::Range(target)) = target.foreign() {
            let target = self.current(target)?;
            self.paste(&target)?;
            self.clip = None;
        }
        Ok(Value::Boolean(true))
    }

    /// Вставляет скопированное целиком.
    pub(super) fn paste(&mut self, target: &Zone) -> Result<(), Fault> {
        let clip = self.clip.take().ok_or_else(|| self.unsupported(EMPTY))?;
        // Вырезанное исчезает со старого места до вставки: места могут
        // пересекаться.
        if clip.is_cut {
            let from = self.current(&clip.from)?;
            self.clear_contents(&from)?;
            self.clear_formats(&from)?;
        }
        for range in &target.ranges {
            let edit = self.book().paste_clip(&clip.cells, &chosen(target, *range));
            self.commit(edit)?;
        }
        if !clip.is_cut {
            self.clip = Some(clip);
        }
        Ok(())
    }

    /// Вставка скопированных строк или столбцов со сдвигом.
    pub(super) fn insert_clip(&mut self, zone: &Zone) -> Result<(), Fault> {
        let clip = self.clip.take().ok_or_else(|| self.unsupported(EMPTY))?;
        let from = clip.from.first();
        let is_rows = from.columns() == ro_calc::MAX_COLUMNS;
        let gap = match is_rows {
            true => i64::from(from.rows()) - 1,
            false => i64::from(from.columns()) - 1,
        };
        let start = zone.first().start;
        let end = match is_rows {
            true => moved(start, gap, i64::from(ro_calc::MAX_COLUMNS) - 1),
            false => moved(start, i64::from(ro_calc::MAX_ROWS) - 1, gap),
        };
        let place = Range::new(start, end.ok_or_else(|| self.beyond())?);
        let place = zone.with(vec![place], Unit::Cells);
        // Буфер на время вставки пуст, поэтому сюда вызов уже не вернётся.
        self.member(&Thing::Range(place.clone()), "insert", &[])?;
        self.clip = Some(clip);
        let own = self.zone(zone.sheet, Range::cell(place.first().start));
        self.paste(&own)
    }

    pub(super) fn paste_special(&mut self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        let names = ["paste", "operation", "skipblanks", "transpose"];
        let [kind, operation, skip, turn] = arranged(given, names)?;
        let kind = whole(&kind)?.unwrap_or(-4104);
        let operation = whole(&operation)?.unwrap_or(-4142);
        let skips = truth(&skip, self.locale())?.unwrap_or(false);
        let is_turned = truth(&turn, self.locale())?.unwrap_or(false);
        let is_plain = operation == -4142 && !skips && !is_turned;
        if matches!(kind, -4104 | 13) && is_plain {
            self.paste(zone)?;
            return Ok(Value::Boolean(true));
        }
        let from = match &self.clip {
            Some(clip) => self.current(&clip.from)?,
            None => return Err(self.unsupported(EMPTY)),
        };
        if kind == 8 {
            self.copy_widths(&from, zone)?;
            return Ok(Value::Boolean(true));
        }
        let (has_values, has_formulas, has_formats) = match kind {
            -4104 | 13 => (false, true, true),
            7 => (false, true, false),
            -4163 => (true, false, false),
            12 => (true, false, true),
            -4123 => (false, true, false),
            11 => (false, true, true),
            -4122 => (false, false, true),
            _ => return Err(Fault::ARGUMENT),
        };
        let source = self.inside(&from).first();
        let cells: Vec<_> = source.cells().collect();
        let start = zone.first().start;
        let place = |cell: ro_calc::Cell| {
            let (row, column) = (
                i64::from(cell.row - source.start.row),
                i64::from(cell.column - source.start.column),
            );
            match is_turned {
                true => moved(start, column, row),
                false => moved(start, row, column),
            }
        };
        let mut operations = Vec::new();
        for cell in &cells {
            let key = CellKey::new(from.sheet, *cell);
            let target = place(*cell).ok_or_else(|| self.beyond())?;
            let target = CellKey::new(zone.sheet, target);
            let value = self.book().book.value(key);
            if skips && value.is_blank() {
                continue;
            }
            let own = self.book().book.formula(key);
            let content = match own.filter(|_| has_formulas && operation == -4142) {
                Some(own) => {
                    let rows = i64::from(target.cell.row) - i64::from(cell.row);
                    let columns = i64::from(target.cell.column) - i64::from(cell.column);
                    let expr = (*own.expr).clone();
                    let expr = ro_calc::syntax::offset_references(expr, rows, columns);
                    Content::Formula(std::sync::Arc::new(ro_calc::Formula::from_expr(
                        expr, own.kind,
                    )))
                }
                None if has_values || has_formulas => {
                    let old = self.book().book.value(target);
                    let number = |own: &ro_calc::Value| match own {
                        ro_calc::Value::Blank => Some(0.0),
                        ro_calc::Value::Number(own) => Some(*own),
                        _ => None,
                    };
                    let both = number(&old).zip(number(&value));
                    match both.and_then(|(old, new)| combined(operation, old, new)) {
                        Some(own) => Content::Value(to_cell(&Value::Double(own))?),
                        None => Content::Value(value),
                    }
                }
                None => continue,
            };
            operations.push(Operation::SetCell {
                key: target,
                content,
            });
        }
        self.commit(Ok(SheetsTransaction::new(LABEL, operations)))?;
        if has_formats {
            for cell in &cells {
                let own = self.book().format(CellKey::new(from.sheet, *cell)).clone();
                let target = place(*cell).ok_or_else(|| self.beyond())?;
                let target = ro_sheets::Selection::cell(CellKey::new(zone.sheet, target));
                let edit = self.book().restyle(&target, |format| {
                    let origin = format.origin;
                    match kind {
                        // Только числовой формат.
                        11 | 12 => format.number = own.number.clone(),
                        _ => *format = own.clone(),
                    }
                    format.origin = origin;
                });
                self.commit(edit)?;
            }
        }
        Ok(Value::Boolean(true))
    }

    fn copy_widths(&mut self, from: &Zone, to: &Zone) -> Result<(), Fault> {
        let own = from.first();
        for gap in 0..own.columns() {
            let layout = self.book().layout(from.sheet).ok_or(Fault::OBJECT)?;
            let width = layout.width(own.start.column + gap);
            let cell = moved(to.first().start, 0, i64::from(gap));
            let cell = cell.ok_or_else(|| self.beyond())?;
            let place = self.zone(to.sheet, Range::cell(cell));
            self.resize_lines(&place, SheetLine::Columns, width)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations_of_special_paste() {
        assert_eq!(combined(2, 3.0, 4.0), Some(7.0));
        assert_eq!(combined(5, 3.0, 4.0), Some(0.75));
        assert_eq!(combined(-4142, 3.0, 4.0), None);
    }
}
