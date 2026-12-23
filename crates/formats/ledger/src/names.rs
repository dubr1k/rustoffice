//! Имена листов, которые примет Excel.

use std::collections::HashSet;

use ro_calc::syntax::{Expr, PrintStyle, RefStyle, parse, print, rename_sheet};
use ro_calc::{Cell, Formula};
use ro_i18n::Language;
use ro_sheets::{Bound, BoundKind, Condition, Criterion, LinkTarget};

use crate::{Extras, Ledger};

const MAX_LENGTH: usize = 31;

fn fits(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_LENGTH
        && !name.contains(['\\', '/', '?', '*', '[', ']', ':'])
        && !name.starts_with('\'')
        && !name.ends_with('\'')
        && !name.chars().any(char::is_control)
}

/// Похожее имя, которого ещё нет в книге.
fn fitted(name: &str, taken: &HashSet<String>) -> String {
    let is_bad = |symbol: char| "\\/?*[]:'".contains(symbol) || symbol.is_control();
    let clean: String = name
        .chars()
        .map(|own| if is_bad(own) { '_' } else { own })
        .collect();
    let clean = match clean.trim() {
        "" => "Sheet",
        known => known,
    };
    let cut = |length: usize| clean.chars().take(length).collect::<String>();
    let first = cut(MAX_LENGTH);
    let others = (2_u32..).map(|number| {
        let tail = format!(" {number}");
        cut(MAX_LENGTH - tail.len()) + &tail
    });
    let mut all = std::iter::once(first).chain(others);
    all.find(|own| !taken.contains(&own.to_lowercase()))
        .unwrap_or_default()
}

impl Ledger {
    /// Меняет имена листов, которых Excel не допускает, вместе со всеми
    /// ссылками на них. Возвращает, были ли такие.
    pub fn fit_names(&mut self) -> bool {
        let mut taken = HashSet::new();
        let mut changes = Vec::new();
        let mut is_changed = false;
        for sheet in &mut self.sheets {
            let is_free = !taken.contains(&sheet.name.to_lowercase());
            if !fits(&sheet.name) || !is_free {
                let name = fitted(&sheet.name, &taken);
                // Ссылки на имя, которое повторилось, ведут на первый лист.
                if is_free {
                    changes.push((sheet.name.clone(), name.clone()));
                }
                sheet.name = name;
                is_changed = true;
            }
            taken.insert(sheet.name.to_lowercase());
        }
        if changes.is_empty() {
            return is_changed;
        }
        let rename = |expr: Expr| {
            let mut all = changes.iter();
            all.try_fold(expr, |expr, (from, to)| Some(rename_sheet(expr, from, to)))
        };
        let formula = |formula: &Formula| {
            let expr = rename((*formula.expr).clone());
            expr.map(|expr| Formula::from_expr(expr, formula.kind).into())
        };
        for sheet in &mut self.sheets {
            for entry in sheet.cells.values_mut() {
                if let Some(own) = entry.formula.as_mut()
                    && let Some(updated) = formula(own)
                {
                    *own = updated;
                }
            }
            let mut text = |own: &mut String| {
                let parsed = parse(own, Language::English, RefStyle::A1, Cell::default());
                if let Some(expr) = parsed.ok().and_then(&rename) {
                    *own = print(&expr, PrintStyle::file());
                }
            };
            visit(&mut sheet.extras, &mut text);
        }
        for name in &mut self.names {
            if let Some(updated) = formula(&name.formula) {
                name.formula = updated;
            }
        }
        true
    }
}

/// Все формулы, которые записаны текстом.
fn visit(extras: &mut Extras, text: &mut impl FnMut(&mut String)) {
    let bound = |own: &mut Bound, text: &mut dyn FnMut(&mut String)| {
        if own.kind == BoundKind::Formula {
            text(&mut own.value);
        }
    };
    for rule in &mut extras.rules {
        match &mut rule.condition {
            Condition::Compare { first, second, .. } => {
                text(first);
                second.iter_mut().for_each(&mut *text);
            }
            Condition::Formula(own) => text(own),
            Condition::Scale(stops) => {
                for stop in stops {
                    bound(&mut stop.bound, text);
                }
            }
            Condition::Bar(bar) => {
                bound(&mut bar.low, text);
                bound(&mut bar.high, text);
            }
            Condition::Icons(icons) => {
                for (own, _) in &mut icons.bounds {
                    bound(own, text);
                }
            }
            _ => {}
        }
    }
    for rule in &mut extras.validations {
        match &mut rule.criterion {
            Criterion::Limits { first, second, .. } => {
                text(first);
                second.iter_mut().for_each(&mut *text);
            }
            // Перечень в кавычках — тоже формула, строка из него не меняется.
            Criterion::List { source, .. } => text(source),
            Criterion::Formula(own) => text(own),
            Criterion::Any | Criterion::Foreign(_) => {}
        }
    }
    for link in &mut extras.links {
        if let LinkTarget::Place(place) = &mut link.target {
            text(place);
        }
    }
    let series = extras
        .charts
        .iter_mut()
        .flat_map(|own| &mut own.chart.series);
    for series in series {
        let formulas = [
            &mut series.name.formula,
            &mut series.categories.formula,
            &mut series.positions.formula,
            &mut series.values.formula,
            &mut series.sizes.formula,
        ];
        formulas.into_iter().flatten().for_each(&mut *text);
    }
}

#[cfg(test)]
mod tests {
    use ro_calc::FormulaKind;

    use super::*;
    use crate::{Entry, Sheet};

    #[test]
    fn long_names_are_cut_with_their_references() {
        let long = "Итоги продаж за первый квартал года";
        let sheet = |name: &str| Sheet {
            name: name.to_owned(),
            ..Sheet::default()
        };
        let mut ledger = Ledger {
            sheets: vec![sheet(long), sheet("Свод")],
            ..Ledger::default()
        };
        let formula = Formula::parse(
            &format!("'{long}'!A1"),
            Language::English,
            FormulaKind::Legacy,
            Cell::default(),
        );
        ledger.sheets[1].cells.insert(
            Cell::default(),
            Entry {
                formula: Some(formula.unwrap().into()),
                ..Entry::default()
            },
        );
        assert!(ledger.fit_names());
        let name = &ledger.sheets[0].name;
        assert_eq!(name.chars().count(), MAX_LENGTH);
        let formula = ledger.sheets[1].cells[&Cell::default()].formula.clone();
        assert_eq!(formula.unwrap().source, format!("'{name}'!A1"));
        assert!(!ledger.fit_names());
    }
}
