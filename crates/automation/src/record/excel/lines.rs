//! Строки, столбцы, объединения, сортировка и отбор.

use std::collections::BTreeMap;

use ro_calc::{Range, Relation, SheetId};
use ro_sheets::{
    ColumnFilter, Join, Operation, RowFilter, SheetLayout, SortArea, SortKey, Test, Top,
};

use super::super::script::{literal, number, truth};
use super::{Scribe, Step, columns, rows, span, whole};
use crate::excel::letters;

/// Столбцов, по которым угадывается порядок сортировки.
const MAX_KEYS: u32 = 64;

/// Идущие подряд номера с одинаковым значением.
fn runs<T: PartialEq + Copy>(items: impl IntoIterator<Item = (u32, T)>) -> Vec<(u32, u32, T)> {
    let mut output: Vec<(u32, u32, T)> = Vec::new();
    for (at, value) in items {
        match output.last_mut() {
            Some((_, last, known)) if *last + 1 == at && *known == value => *last = at,
            _ => output.push((at, at, value)),
        }
    }
    output
}

/// Номера, у которых изменилась величина, и новая величина.
fn changed(was: &BTreeMap<u32, f64>, now: &BTreeMap<u32, f64>, usual: f64) -> BTreeMap<u32, f64> {
    let all = was.keys().chain(now.keys());
    let all = all.filter(|own| was.get(own) != now.get(own));
    all.map(|own| (*own, now.get(own).copied().unwrap_or(usual)))
        .collect()
}

fn layouts<'a>(step: &'a Step<'_>, sheet: SheetId) -> Option<(&'a SheetLayout, &'a SheetLayout)> {
    step.was.layout(sheet).zip(step.now.layout(sheet))
}

/// Аргументы `AutoFilter` для одного столбца. `None` — такого отбора в
/// объектной модели нет.
fn criterion(filter: &ColumnFilter) -> Option<String> {
    let sign = |own: &Test| {
        let sign = match own.relation {
            Relation::Equal => "=",
            Relation::NotEqual => "<>",
            Relation::Less => "<",
            Relation::LessEqual => "<=",
            Relation::Greater => ">",
            Relation::GreaterEqual => ">=",
        };
        literal(&format!("{sign}{}", own.operand.trim()))
    };
    Some(match filter {
        ColumnFilter::Values { list, group: None } => {
            let items: Vec<String> = list.iter().map(|own| literal(own)).collect();
            let items = items.join(", ");
            format!("Criteria1:=Array({items}), Operator:=xlFilterValues")
        }
        ColumnFilter::Tests {
            first,
            second: None,
        } => format!("Criteria1:={}", sign(first)),
        ColumnFilter::Tests {
            first,
            second: Some((join, second)),
        } => {
            let join = match join {
                Join::And => "xlAnd",
                Join::Or => "xlOr",
            };
            format!(
                "Criteria1:={}, Operator:={join}, Criteria2:={}",
                sign(first),
                sign(second)
            )
        }
        ColumnFilter::Top(Top {
            count,
            is_percent,
            is_bottom,
        }) => {
            let kind = match (is_bottom, is_percent) {
                (false, false) => "xlTop10Items",
                (true, false) => "xlBottom10Items",
                (false, true) => "xlTop10Percent",
                (true, true) => "xlBottom10Percent",
            };
            format!("Criteria1:=\"{count}\", Operator:={kind}")
        }
        ColumnFilter::Average { is_above } => {
            let kind = match is_above {
                true => "xlFilterAboveAverage",
                false => "xlFilterBelowAverage",
            };
            format!("Criteria1:={kind}, Operator:=xlFilterDynamic")
        }
        ColumnFilter::Blank => "Criteria1:=\"=\"".to_owned(),
        ColumnFilter::Values { group: Some(_), .. } | ColumnFilter::Quarter(_) => return None,
    })
}

impl Scribe {
    pub(super) fn unmerge(&mut self, step: &Step<'_>, sheet: SheetId) {
        let Some((was, now)) = layouts(step, sheet) else {
            return;
        };
        for range in was.merged.iter().filter(|own| !now.merged.contains(own)) {
            self.go(step.now, sheet);
            self.script.code(format!("{}.UnMerge", span(*range)));
        }
    }

    pub(super) fn merge(&mut self, step: &Step<'_>, sheet: SheetId) {
        let Some((was, now)) = layouts(step, sheet) else {
            return;
        };
        for range in now.merged.iter().filter(|own| !was.merged.contains(own)) {
            self.go(step.now, sheet);
            self.script.code(format!("{}.Merge", span(*range)));
        }
    }

    pub(super) fn sizes(&mut self, step: &Step<'_>, sheet: SheetId) {
        let Some((was, now)) = layouts(step, sheet) else {
            return;
        };
        let widths = changed(&was.widths, &now.widths, now.default_width);
        for (first, last, size) in runs(widths) {
            self.go(step.now, sheet);
            let target = whole(columns(first, last));
            let size = number(letters(size));
            self.script.code(format!("{target}.ColumnWidth = {size}"));
        }
        let heights = changed(&was.heights, &now.heights, now.default_height);
        for (first, last, size) in runs(heights) {
            self.go(step.now, sheet);
            let target = whole(rows(first, last));
            let size = number((size * 100.0).round() / 100.0);
            self.script.code(format!("{target}.RowHeight = {size}"));
        }
    }

    pub(super) fn hidden(&mut self, step: &Step<'_>, sheet: SheetId) {
        let Some((was, now)) = layouts(step, sheet) else {
            return;
        };
        let known = |book: &ro_sheets::Workbook| {
            let own = book.book.sheet(sheet);
            own.map(|own| own.hidden_rows.clone()).unwrap_or_default()
        };
        let (old, new) = (known(&step.was), known(step.now));
        let lines = [
            (&old, &new, rows as fn(u32, u32) -> Range),
            (&was.hidden_columns, &now.hidden_columns, columns),
        ];
        for (old, new, range) in lines {
            let changes = old.symmetric_difference(new);
            for (first, last, own) in runs(changes.map(|own| (*own, new.contains(own)))) {
                self.go(step.now, sheet);
                let target = whole(range(first, last));
                self.script
                    .code(format!("{target}.Hidden = {}", truth(own)));
            }
        }
    }

    pub(super) fn frozen(&mut self, step: &Step<'_>, sheet: SheetId) {
        let Some((was, now)) = layouts(step, sheet) else {
            return;
        };
        if was.frozen == now.frozen {
            return;
        }
        self.go(step.now, sheet);
        if now.frozen == ro_calc::Cell::default() {
            return self.script.code("ActiveWindow.FreezePanes = False");
        }
        self.script.with(
            "ActiveWindow",
            &[
                format!(".SplitColumn = {}", now.frozen.column),
                format!(".SplitRow = {}", now.frozen.row),
                ".FreezePanes = True".to_owned(),
            ],
        );
    }

    /// Столбец и порядок в истории не записаны: их находит повторная
    /// сортировка, которая даёт те же места строк.
    pub(super) fn sort(
        &mut self,
        step: &Step<'_>,
        sheet: SheetId,
        range: Range,
        order: &[u32],
    ) -> bool {
        let area = SortArea {
            range,
            has_header: false,
        };
        let gives = |key: SortKey| {
            let own = step.was.sort(sheet, area, &[key]);
            own.is_ok_and(|own| {
                own.operations.iter().any(|own| {
                    matches!(own, Operation::SortRows { order: found, .. } if **found == *order)
                })
            })
        };
        // Обычно сортируют по столбцу, в котором стоит курсор.
        let near = step.before.active.column;
        let near = (range.start.column..=range.end.column).contains(&near);
        let near = near.then_some(step.before.active.column);
        let all = (range.start.column..=range.end.column).take(MAX_KEYS as usize);
        let keys = near
            .into_iter()
            .chain(all)
            .flat_map(|column| [false, true].map(|descending| SortKey { column, descending }));
        let Some(key) = keys.into_iter().find(|own| gives(*own)) else {
            return false;
        };
        self.go(&step.was, sheet);
        let first = ro_calc::Cell::new(range.start.row, key.column);
        let order = match key.descending {
            true => "xlDescending",
            false => "xlAscending",
        };
        self.script.code(format!(
            "{}.Sort Key1:={}, Order1:={order}, Header:=xlNo",
            span(range),
            span(Range::cell(first))
        ));
        true
    }

    pub(super) fn filter(&mut self, step: &Step<'_>, sheet: SheetId) -> bool {
        let Some((was, now)) = layouts(step, sheet) else {
            return true;
        };
        if was.filter == now.filter {
            return true;
        }
        self.go(step.now, sheet);
        let Some(new) = &now.filter else {
            self.script.code("ActiveSheet.AutoFilterMode = False");
            return true;
        };
        let old = was.filter.as_ref();
        let old = old.filter(|own| own.range == new.range);
        if old.is_none() && was.filter.is_some() {
            self.script.code("ActiveSheet.AutoFilterMode = False");
        }
        self.conditions(old, new)
    }

    fn conditions(&mut self, old: Option<&RowFilter>, new: &RowFilter) -> bool {
        let target = span(new.range);
        let known = |column: &u32| old.and_then(|own| own.columns.get(column));
        if old.is_none() && new.columns.is_empty() {
            self.script.code(format!("{target}.AutoFilter"));
        }
        let mut is_done = true;
        for (column, filter) in &new.columns {
            if known(column) == Some(filter) {
                continue;
            }
            let field = column - new.range.start.column + 1;
            match criterion(filter) {
                Some(own) => self
                    .script
                    .code(format!("{target}.AutoFilter Field:={field}, {own}")),
                None => is_done = false,
            }
        }
        let gone = old.into_iter().flat_map(|own| own.columns.keys());
        for column in gone.filter(|own| !new.columns.contains_key(own)) {
            let field = column - new.range.start.column + 1;
            self.script
                .code(format!("{target}.AutoFilter Field:={field}"));
        }
        is_done
    }
}
