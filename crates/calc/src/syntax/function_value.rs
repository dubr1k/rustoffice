//! Сокращённая запись LAMBDA. Например, SUM в BYROW(A1:B2,SUM) передана
//! как значение. В XLSX такую функцию обозначает префикс _xleta.

use ro_i18n::Language;

use super::{Expr, FormulaLocale};
use crate::catalog;

pub(super) fn stored(name: &str) -> Option<Expr> {
    let (prefix, token) = name.split_once('.')?;
    if !prefix.eq_ignore_ascii_case("_xleta") {
        return None;
    }
    let entry = catalog::find(&token.to_uppercase())?;
    Some(Expr::Function(entry.name))
}

/// Имена LET и LAMBDA видны во вложенных вызовах. После выхода из
/// аргументов той же функции возвращаемся к внешней области видимости.
#[derive(Default)]
pub(super) struct Parameters(Vec<String>);

impl Parameters {
    pub fn depth(&self) -> usize {
        self.0.len()
    }

    /// Объявлена ли переменная LET или параметр LAMBDA с таким именем.
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains(&name.to_uppercase())
    }

    pub fn restore(&mut self, depth: usize) {
        self.0.truncate(depth);
    }

    pub fn argument(&mut self, owner: &str, args: &mut [Expr], last: bool, locale: Language) {
        let index = args.len() - 1;
        let function = match owner {
            "BYROW" | "BYCOL" => index == 1,
            "MAKEARRAY" | "REDUCE" | "SCAN" | "GROUPBY" => index == 2,
            "PIVOTBY" => index == 3,
            "MAP" => last && index > 0,
            "LET" => index % 2 == 1,
            _ => false,
        };
        if function {
            self.resolve(&mut args[index], locale);
        }
        if last {
            return;
        }
        let binding = match owner {
            "LAMBDA" => &args[index],
            "LET" if index % 2 == 1 => &args[index - 1],
            _ => return,
        };
        match binding {
            Expr::Name { sheets: None, name } => self.0.push(name.to_uppercase()),
            Expr::Structured(col) if col.table.is_none() && col.items.is_empty() => {
                if let Some((name, None)) = &col.columns {
                    self.0.push(name.to_uppercase());
                }
            }
            _ => {}
        }
    }

    fn resolve(&self, expr: &mut Expr, locale: Language) {
        match expr {
            Expr::Name { sheets: None, name } if !self.0.contains(&name.to_uppercase()) => {
                if let Some(entry) = catalog::find(&locale.canonical_function(name)) {
                    *expr = Expr::Function(entry.name);
                }
            }
            // Несколько функций группировки в строке или столбце.
            Expr::Call(name, args) if matches!(name.as_str(), "HSTACK" | "VSTACK") => {
                for arg in args {
                    self.resolve(arg, locale);
                }
            }
            _ => {}
        }
    }
}
