//! Автофильтр: он хранится среди областей данных книги.

use std::collections::{BTreeMap, BTreeSet};

use ro_calc::Relation;
use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_sheets::{ColumnFilter, Join, RowFilter, Test, Top};

use super::Reader;
use crate::formula;

impl Reader<'_> {
    pub(super) fn filters(&mut self, list: NodeId) {
        let part = self.part;
        for node in part.children(list, "table:database-range") {
            if !part.flag(node, "table:display-filter-buttons") {
                continue;
            }
            let place = part.attribute(node, "table:target-range-address");
            let place = formula::address::ranges(place.as_deref().unwrap_or_default());
            let Some((Some(name), range)) = place.into_iter().next() else {
                continue;
            };
            let Some(index) = self.index(&name) else {
                continue;
            };
            // У листа Excel один отбор.
            if self.ledger.sheets[index].extras.filter.is_some() || range.rows() < 2 {
                continue;
            }
            let mut filter = RowFilter {
                range,
                columns: BTreeMap::new(),
            };
            if let Some(conditions) = part.child(node, "table:filter") {
                match self.columns_of(conditions, range.start.column) {
                    Some(columns) => filter.columns = columns,
                    // Строки остаются скрытыми, но условие неизвестно.
                    None => self.notice(Phrase::new(
                        "Условия части фильтров не перенесены, строки остались скрытыми",
                        "Conditions of some filters were not carried over, the rows stay hidden",
                    )),
                }
            }
            self.ledger.sheets[index].extras.filter = Some(filter);
        }
    }

    fn columns_of(&self, node: NodeId, first: u32) -> Option<BTreeMap<u32, ColumnFilter>> {
        let part = self.part;
        let mut columns: BTreeMap<u32, ColumnFilter> = BTreeMap::new();
        let mut add = |node: NodeId, join: Join| {
            let (column, own) = self.one(node)?;
            let column = first.checked_add(column)?;
            let own = match columns.remove(&column) {
                Some(known) => known.joined(join, own)?,
                None => own,
            };
            columns.insert(column, own);
            Some(())
        };
        for child in part.elements(node) {
            match part.name(child).1 {
                "filter-condition" => add(child, Join::And)?,
                "filter-and" => {
                    for inner in part.elements(child) {
                        match part.name(inner).1 {
                            "filter-condition" => add(inner, Join::And)?,
                            "filter-or" => {
                                for own in part.elements(inner) {
                                    add(own, Join::Or)?;
                                }
                            }
                            _ => return None,
                        }
                    }
                }
                // «Или» между разными столбцами Excel не умеет.
                "filter-or" => {
                    let numbers = part.elements(child);
                    let numbers = numbers.map(|own| part.number(own, "table:field-number"));
                    let numbers: BTreeSet<_> = numbers.collect();
                    if numbers.len() != 1 {
                        return None;
                    }
                    for own in part.elements(child) {
                        add(own, Join::Or)?;
                    }
                }
                _ => return None,
            }
        }
        Some(columns)
    }

    fn one(&self, node: NodeId) -> Option<(u32, ColumnFilter)> {
        let part = self.part;
        let column = u32::try_from(part.number(node, "table:field-number")?).ok()?;
        let value = part.attribute(node, "table:value").unwrap_or_default();
        let items = part.children(node, "table:filter-set-item");
        let items = items.filter_map(|item| part.attribute(item, "table:value"));
        let items: BTreeSet<String> = items.collect();
        if !items.is_empty() {
            return Some((column, ColumnFilter::values(items)));
        }
        let test = |relation: Relation, operand: String| ColumnFilter::Tests {
            first: Test { relation, operand },
            second: None,
        };
        // Кроме равенства, числа и текста сравнения одинаковы.
        let own = match part.attribute(node, "table:operator")?.as_str() {
            "=" if value.is_empty() => ColumnFilter::Blank,
            "=" => ColumnFilter::values(BTreeSet::from([value])),
            "!=" => test(Relation::NotEqual, value),
            "<" => test(Relation::Less, value),
            "<=" => test(Relation::LessEqual, value),
            ">" => test(Relation::Greater, value),
            ">=" => test(Relation::GreaterEqual, value),
            "empty" => ColumnFilter::Blank,
            "!empty" => test(Relation::NotEqual, " ".to_owned()),
            "contains" => test(Relation::Equal, format!("*{value}*")),
            "!contains" => test(Relation::NotEqual, format!("*{value}*")),
            "begins" => test(Relation::Equal, format!("{value}*")),
            "!begins" => test(Relation::NotEqual, format!("{value}*")),
            "ends" => test(Relation::Equal, format!("*{value}")),
            "!ends" => test(Relation::NotEqual, format!("*{value}")),
            kind => {
                let (is_percent, is_bottom) = match kind {
                    "top values" => (false, false),
                    "bottom values" => (false, true),
                    "top percent" => (true, false),
                    "bottom percent" => (true, true),
                    _ => return None,
                };
                ColumnFilter::Top(Top {
                    count: value.trim().parse().ok()?,
                    is_percent,
                    is_bottom,
                })
            }
        };
        Some((column, own))
    }
}
