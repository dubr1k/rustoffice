//! Перестановка строк диапазона.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use super::cells::deep;
use super::{Book, BookError, Content, Formula, FormulaKind, Record};
use crate::address::{Cell, CellKey, MAX_ROWS, Range, SheetId};
use crate::syntax::{Expr, offset_references};

/// Формулы диапазона до перестановки вместе с сохранёнными значениями.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Reordered {
    formulas: Vec<(Cell, Record)>,
}

impl Book {
    /// Переставляет строки диапазона: на место `i` встаёт прежняя строка
    /// `order[i]`, обе считаются от начала диапазона.
    ///
    /// Формула переезжает как при копировании: относительные ссылки
    /// отсчитываются от нового места, поэтому ссылка на свою строку остаётся
    /// на своей. Ссылки на диапазон извне не меняются. `back` возвращает
    /// формулы, какими они были до прямой перестановки.
    pub fn reorder_rows(
        &mut self,
        id: SheetId,
        range: Range,
        order: &[u32],
        back: Option<&Reordered>,
    ) -> Result<Reordered, BookError> {
        let place = inverse_order(range, order).ok_or(BookError::OutOfSheet)?;
        for (key, spill) in self.spills.iter().filter(|(key, _)| key.sheet == id) {
            if spill.intersection(&range).is_some() {
                return Err(BookError::ArrayMember(*key));
            }
        }
        let first = range.start.row;
        let target = |row: u32| first + place[(row - first) as usize];
        let sheet = self.sheet(id).ok_or(BookError::UnknownSheet)?;
        let mut previous = Vec::new();
        let mut formulas = Vec::new();
        for (cell, record) in sheet.records_in(range) {
            let Content::Formula(formula) = &record.content else {
                continue;
            };
            let key = CellKey::new(id, cell);
            if matches!(formula.kind, FormulaKind::Array { .. }) {
                return Err(BookError::ArrayMember(key));
            }
            previous.push((cell, record.clone()));
            if back.is_some() {
                continue;
            }
            let row = target(cell.row);
            let mut record = record.clone();
            if row != cell.row {
                let moved = shifted(formula, i64::from(row) - i64::from(cell.row));
                record.content = Content::Formula(Arc::new(moved.ok_or(BookError::OutOfSheet)?));
            }
            formulas.push((Cell::new(row, cell.column), record));
        }
        if let Some(back) = back {
            formulas.clone_from(&back.formulas);
        }
        let old: HashSet<CellKey> = previous
            .iter()
            .map(|(cell, _)| CellKey::new(id, *cell))
            .collect();
        self.graph.remove_all(&old);
        self.blocked.retain(|key, _| !old.contains(key));
        self.move_records(id, range, &target);
        for (cell, record) in formulas {
            let key = CellKey::new(id, cell);
            if let Content::Formula(formula) = &record.content {
                let (areas, volatile) = self.precedents(key, &formula.expr);
                self.graph.insert(key, areas, volatile);
            }
            self.put(key, record);
        }
        Ok(Reordered { formulas: previous })
    }

    /// Переносит записи столбцов и отмечает места, где содержимое сменилось.
    fn move_records(&mut self, id: SheetId, range: Range, target: &impl Fn(u32) -> u32) {
        let Some(sheet) = self.sheet_mut(id) else {
            return;
        };
        let mut changed = Vec::new();
        let columns = range.start.column..=range.end.column;
        for (column, rows) in sheet.columns.range_mut(columns) {
            let mut part = rows.split_off(&range.start.row);
            let mut below = part.split_off(&(range.end.row + 1));
            let mut moved: BTreeMap<u32, Record> = BTreeMap::new();
            for (row, record) in part {
                let to = target(row);
                if to != row {
                    changed.push(CellKey::new(id, Cell::new(row, *column)));
                    changed.push(CellKey::new(id, Cell::new(to, *column)));
                }
                moved.insert(to, record);
            }
            rows.append(&mut moved);
            rows.append(&mut below);
        }
        self.changed.extend(changed);
    }
}

/// Новое место каждой прежней строки. `None`, если это не перестановка.
fn inverse_order(range: Range, order: &[u32]) -> Option<Vec<u32>> {
    if order.len() != range.rows() as usize || range.end.row >= MAX_ROWS {
        return None;
    }
    let mut place = vec![u32::MAX; order.len()];
    for (to, from) in order.iter().enumerate() {
        let known = place.get_mut(*from as usize)?;
        if *known != u32::MAX {
            return None;
        }
        *known = to as u32;
    }
    Some(place)
}

/// Формула на другой строке. `None`, если ссылка вышла бы за край листа.
fn shifted(formula: &Formula, rows: i64) -> Option<Formula> {
    deep(formula.source.len(), || {
        let expr = offset_references((*formula.expr).clone(), rows, 0);
        (broken(&expr) == broken(&formula.expr)).then(|| Formula::from_expr(expr, formula.kind))
    })
}

fn broken(expr: &Expr) -> usize {
    let mut count = 0;
    expr.visit(&mut |node| count += usize::from(matches!(node, Expr::BrokenReference(_))));
    count
}

impl Formula {
    /// Формула, какой она станет в ячейке на столько строк и столбцов дальше.
    pub fn offset(&self, rows: i64, columns: i64) -> Self {
        deep(self.source.len(), || {
            let expr = offset_references((*self.expr).clone(), rows, columns);
            Self::from_expr(expr, self.kind)
        })
    }

    /// Останутся ли ссылки формулы на листе, если перенести её на `rows` строк.
    pub fn can_shift(&self, rows: i64) -> bool {
        let mut fits = true;
        self.expr.visit(&mut |node| {
            let Expr::Reference(reference) = node else {
                return;
            };
            let corners = std::iter::once(reference.start).chain(reference.end);
            for axis in corners.filter_map(|corner| corner.row) {
                let row = i64::from(axis.index) + rows;
                fits &= axis.absolute || (0..i64::from(MAX_ROWS)).contains(&row);
            }
        });
        fits
    }
}
