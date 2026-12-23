//! Точка в формуле: имя книги с точкой или поле значения.

use std::sync::Arc;

use super::{Book, Formula};
use crate::address::{CellKey, SheetId};
use crate::catalog;
use crate::rich::{Annotation, Rich};
use crate::syntax::{Expr, PrintStyle, field, print};

impl Book {
    /// Поля и собственный формат значения ячейки.
    pub fn rich(&self, key: CellKey) -> Option<&Arc<Rich>> {
        match self.annotation(key)?.as_ref() {
            Annotation::Rich(rich) => Some(rich),
            Annotation::Reading(_) => None,
        }
    }

    /// Чтение японского текста, сохранённое в файле.
    pub fn reading(&self, key: CellKey) -> Option<&Arc<str>> {
        match self.annotation(key)?.as_ref() {
            Annotation::Reading(text) => Some(text),
            Annotation::Rich(_) => None,
        }
    }

    pub fn annotation(&self, key: CellKey) -> Option<&Arc<Annotation>> {
        self.record(key)?.annotation.as_ref()
    }

    /// Дополняет уже загруженное значение тем, что файл хранит отдельно.
    pub fn annotate(&mut self, key: CellKey, annotation: Arc<Annotation>) {
        if let Some(record) = self.record_mut(key) {
            record.annotation = Some(annotation);
        }
    }

    /// Разбор не знает имён книги. `Q1.Sales` читается как поле ячейки, но
    /// остаётся именем, если такое имя есть. `Prices.Close` — наоборот.
    pub fn with_dots(&self, formula: Arc<Formula>, sheet: SheetId) -> Arc<Formula> {
        let mut found = false;
        formula.expr.visit(&mut |node| {
            found |= match node {
                Expr::Name { sheets: None, name } => name.contains('.'),
                _ => field::split(node).is_some(),
            };
        });
        if !found {
            return formula;
        }
        let updated = (*formula.expr).clone().transform(&mut |node| {
            let changed = self.dotted(&node, sheet);
            changed.unwrap_or(node)
        });
        match updated == *formula.expr {
            true => formula,
            false => Arc::new(Formula::from_expr(updated, formula.kind)),
        }
    }

    fn dotted(&self, node: &Expr, sheet: SheetId) -> Option<Expr> {
        if let Expr::Name { sheets: None, name } = node {
            let (base, path) = name.split_once('.')?;
            let known = self.find_name(name, sheet).is_some()
                || catalog::find(&name.to_uppercase()).is_some()
                || path.split('.').any(str::is_empty);
            if known || self.find_name(base, sheet).is_none() {
                return None;
            }
            let base = Expr::Name {
                sheets: None,
                name: base.to_owned(),
            };
            return Some(field::path(base, path));
        }
        let (value, name) = field::split(node)?;
        // Внутреннее поле уже могло стать частью имени: `Q1.Sales.Total`.
        let base = match value {
            Expr::Reference(reference) if reference.sheets.is_none() => {
                print(value, PrintStyle::file())
            }
            Expr::Name { sheets: None, name } if name.contains('.') => name.clone(),
            _ => return None,
        };
        let whole = format!("{base}.{name}");
        self.find_name(&whole, sheet)?;
        Some(Expr::Name {
            sheets: None,
            name: whole,
        })
    }
}
