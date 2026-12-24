//! Один проход по строкам. Для группировки храним ключи и накопители,
//! без копии всех исходных строк.

use super::data::{Datum, Source, Test};
use super::prepare::{Errors, Row};
use super::{Aggregate, LIMIT, MAX_OUTPUT, MAX_TEXT, Transform, check_stop};
use crate::EditError;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone)]
struct Accumulator {
    count: usize,
    value: f64,
    sum: ro_calc::numeric::Sum,
}

impl Accumulator {
    fn push(&mut self, n: f64, function: Aggregate) -> bool {
        self.value = match function {
            Aggregate::Min if self.count > 0 => self.value.min(n),
            Aggregate::Max if self.count > 0 => self.value.max(n),
            Aggregate::Min | Aggregate::Max => n,
            Aggregate::Sum | Aggregate::Average => {
                self.sum.add(n);
                self.sum.value()
            }
        };
        self.count += 1;
        self.value.is_finite()
    }

    fn result(self, function: Aggregate) -> Datum {
        match function {
            Aggregate::Sum => Datum::number(self.value),
            _ if self.count == 0 => Datum::Blank,
            Aggregate::Average => Datum::number(self.value / self.count as f64),
            _ => Datum::number(self.value),
        }
    }
}

struct Group {
    count: usize,
    values: Vec<Accumulator>,
}

impl Group {
    fn new(plan: &Transform) -> Self {
        Self {
            count: 0,
            values: vec![Accumulator::default(); plan.totals.len()],
        }
    }

    fn finish(self, mut key: Vec<Datum>, plan: &Transform) -> Vec<Datum> {
        key.push(Datum::number(self.count as f64));
        for (acc, total) in self.values.into_iter().zip(&plan.totals) {
            key.push(acc.result(total.function));
        }
        key
    }
}

struct Budget {
    cells: usize,
    bytes: usize,
}

impl Budget {
    fn reserve(&mut self, key: &[Datum], width: usize) -> Result<(), EditError> {
        self.cells += width;
        for value in key {
            if let Datum::Text(text) = value {
                self.bytes = self.bytes.saturating_add(text.len());
            }
        }
        if self.cells > MAX_OUTPUT || self.bytes > MAX_TEXT {
            return Err(EditError::Rule(LIMIT));
        }
        Ok(())
    }
}

impl Row<'_> {
    fn matches(&self, tests: &[Test]) -> Result<bool, EditError> {
        for test in tests {
            if !test.accepts(&self.read(test.column)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn accumulate(&self, group: &mut Group, plan: &Transform) -> Result<(), EditError> {
        group.count += 1;
        for (acc, total) in group.values.iter_mut().zip(&plan.totals) {
            let item = self.read(total.column)?;
            if item == Datum::Blank {
                continue;
            }
            let bad = || self.bad_cell(total.column);
            let number = item.numeric().ok_or_else(bad)?;
            if !acc.push(number, total.function) {
                return Err(bad());
            }
        }
        Ok(())
    }
}

impl Source<'_> {
    pub fn collect(
        &self,
        plan: &Transform,
        fields: &[u32],
        tests: &[Test],
        stop: &dyn Fn() -> bool,
    ) -> Result<(usize, Vec<Vec<Datum>>), EditError> {
        let range = self.area.range;
        let width = fields.len() + usize::from(plan.grouped()) + plan.totals.len();
        let mut budget = Budget {
            cells: width,
            bytes: 0,
        };
        let mut groups = BTreeMap::new();
        if fields.is_empty() {
            budget.reserve(&[], width)?;
            groups.insert(Vec::new(), Group::new(plan));
        }
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        let mut matched = 0;
        let mut errors = Errors::default();
        for index in range.start.row + 1..=range.end.row {
            check_stop(stop)?;
            let Some(row) = self.prepare_row(index, &mut errors)? else {
                continue;
            };
            if !row.matches(tests)? {
                continue;
            }
            matched += 1;
            let key = fields
                .iter()
                .map(|&c| row.read(c))
                .collect::<Result<Vec<_>, _>>()?;
            if plan.grouped() {
                let group = match groups.entry(key) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        budget.reserve(entry.key(), width)?;
                        entry.insert(Group::new(plan))
                    }
                };
                row.accumulate(group, plan)?;
            } else if !plan.distinct || seen.insert(key.clone()) {
                budget.reserve(&key, width)?;
                rows.push(key);
            }
        }
        errors.check(self.model.book.environment.language)?;
        rows.extend(
            groups
                .into_iter()
                .map(|(key, group)| group.finish(key, plan)),
        );
        check_stop(stop)?;
        if let Some(column) = plan.order_by {
            let i = column as usize - 1;
            rows.sort_by(|a, b| {
                let order = a[i].cmp(&b[i]);
                if plan.descending {
                    order.reverse()
                } else {
                    order
                }
            });
        }
        Ok((matched, rows))
    }
}
