//! Автофильтры среди областей данных книги.

use ro_calc::Relation;
use ro_i18n::Phrase;
use ro_odf::attribute;
use ro_sheets::{ColumnFilter, Join, Test};

use super::Writer;
use crate::formula::address::range_text;

/// Условие со знаком и значением.
fn condition(field: u32, sign: &str, value: &str) -> String {
    let is_number = value.parse::<f64>().is_ok();
    let kind = match is_number {
        true => " table:data-type=\"number\"",
        false => "",
    };
    format!(
        "<table:filter-condition table:field-number=\"{field}\"{}{}{kind}/>",
        attribute("table:value", value),
        attribute("table:operator", sign)
    )
}

/// Сравнение. Знаки `*` по краям превращаются в «содержит» и «начинается».
fn test(field: u32, test: &Test) -> String {
    let operand = test.operand.as_str();
    if operand.trim().is_empty() {
        let sign = match test.relation {
            Relation::NotEqual => "!empty",
            _ => "empty",
        };
        return condition(field, sign, "");
    }
    let (sign, not) = match test.relation {
        Relation::Equal => ("=", ""),
        Relation::NotEqual => ("!=", "!"),
        Relation::Less => ("<", ""),
        Relation::LessEqual => ("<=", ""),
        Relation::Greater => (">", ""),
        Relation::GreaterEqual => (">=", ""),
    };
    if matches!(test.relation, Relation::Equal | Relation::NotEqual) {
        let before = operand.strip_prefix('*');
        let after = operand.strip_suffix('*');
        let both = before.and_then(|own| own.strip_suffix('*'));
        let (kind, inner) = match (both, before, after) {
            (Some(inner), ..) => ("contains", inner),
            (_, Some(inner), _) => ("ends", inner),
            (.., Some(inner)) => ("begins", inner),
            _ => ("", operand),
        };
        if !kind.is_empty() && !inner.is_empty() && !inner.contains(['*', '?', '~']) {
            return condition(field, &format!("{not}{kind}"), inner);
        }
    }
    condition(field, sign, operand)
}

/// Условие столбца. `None` — в OpenDocument такого нет.
fn column(field: u32, filter: &ColumnFilter) -> Option<String> {
    Some(match filter {
        ColumnFilter::Values { list, group: None } => {
            let items = list.iter().map(|value| {
                format!(
                    "<table:filter-set-item{}/>",
                    attribute("table:value", value)
                )
            });
            let first = list.first().map_or("", String::as_str);
            format!(
                "<table:filter-condition table:field-number=\"{field}\"{} table:operator=\"=\">{}</table:filter-condition>",
                attribute("table:value", first),
                items.collect::<String>()
            )
        }
        ColumnFilter::Tests { first, second } => {
            let own = test(field, first);
            match second {
                None => own,
                Some((Join::And, second)) => own + &test(field, second),
                Some((Join::Or, second)) => format!(
                    "<table:filter-or>{own}{}</table:filter-or>",
                    test(field, second)
                ),
            }
        }
        ColumnFilter::Top(top) => {
            let sign = match (top.is_percent, top.is_bottom) {
                (false, false) => "top values",
                (false, true) => "bottom values",
                (true, false) => "top percent",
                (true, true) => "bottom percent",
            };
            condition(field, sign, &top.count.to_string())
        }
        ColumnFilter::Blank => condition(field, "empty", ""),
        ColumnFilter::Values { .. } | ColumnFilter::Average { .. } | ColumnFilter::Quarter(_) => {
            return None;
        }
    })
}

impl Writer<'_> {
    pub(super) fn filters(&mut self) -> String {
        let ledger = self.ledger;
        let mut output = String::new();
        for (index, sheet) in ledger.sheets.iter().enumerate() {
            let Some(filter) = &sheet.extras.filter else {
                continue;
            };
            let mut conditions = String::new();
            for (at, own) in &filter.columns {
                match column(at - filter.range.start.column.min(*at), own) {
                    Some(text) => conditions += &text,
                    None => self.notice(Phrase::new(
                        "Условия части фильтров не записаны, строки остались скрытыми",
                        "Conditions of some filters were not written, the rows stay hidden",
                    )),
                }
            }
            output += &format!(
                "<table:database-range table:name=\"__Anonymous_Sheet_DB__{index}\"{} table:display-filter-buttons=\"true\"",
                attribute(
                    "table:target-range-address",
                    &range_text(&sheet.name, filter.range)
                )
            );
            output += &match conditions.is_empty() {
                true => "/>".to_owned(),
                false => format!(
                    "><table:filter><table:filter-and>{conditions}</table:filter-and></table:filter></table:database-range>"
                ),
            };
        }
        match output.is_empty() {
            true => output,
            false => format!("<table:database-ranges>{output}</table:database-ranges>"),
        }
    }
}
