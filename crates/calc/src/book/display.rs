//! Показ формулы пользователю.
//!
//! Формулы старых книг сводят диапазон к одной ячейке неявно. При показе это
//! место отмечается знаком `@`, как в Excel: после правки формула становится
//! динамической, и без знака её смысл изменился бы.

use ro_i18n::Language;

use super::{Book, Formula, FormulaKind};
use crate::address::{CellKey, SheetId};
use crate::functions::{self, Class};
use crate::syntax::{BinaryOp, Expr, PrintStyle, print};
use crate::value::{ErrorKind, Value};

/// Что ждёт от выражения его окружение.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Scalar,
    /// Ссылка или массив передаются целиком.
    Whole,
}

/// Функции, которые возвращают массив даже для одной ячейки.
const RETURNS_ARRAY: &[&str] = &[
    "BYCOL",
    "BYROW",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "DROP",
    "EXPAND",
    "FILTER",
    "FREQUENCY",
    "GROUPBY",
    "GROWTH",
    "HSTACK",
    "LAMBDA",
    "LET",
    "LINEST",
    "LOGEST",
    "MAKEARRAY",
    "MAP",
    "MINVERSE",
    "MMULT",
    "MODE.MULT",
    "MUNIT",
    "PIVOTBY",
    "RANDARRAY",
    "REGEXEXTRACT",
    "SCAN",
    "SEQUENCE",
    "SORT",
    "SORTBY",
    "TAKE",
    "TEXTSPLIT",
    "TOCOL",
    "TOROW",
    "TRANSPOSE",
    "TREND",
    "UNIQUE",
    "VSTACK",
    "WRAPCOLS",
    "WRAPROWS",
];

impl Book {
    /// Текст формулы для строки ввода, со знаком равенства.
    pub fn formula_text(&self, key: CellKey, language: Language) -> Option<String> {
        let formula: &Formula = self.formula(key)?;
        if formula.kind != FormulaKind::Legacy {
            let expr = self.named_links((*formula.expr).clone());
            let text = print(&expr, PrintStyle::display(language));
            return Some(format!("={text}"));
        }
        let marked = self.mark((*formula.expr).clone(), Need::Scalar, key.sheet);
        let marked = self.named_links(marked);
        Some(format!(
            "={}",
            print(&marked, PrintStyle::display(language))
        ))
    }

    /// Изменился бы смысл формулы, если бы старая версия Excel сводила
    /// диапазоны к одной ячейке. Такие формулы файл хранит как массивы.
    pub fn needs_array(&self, key: CellKey) -> bool {
        let Some(formula) = self.formula(key) else {
            return false;
        };
        if formula.kind != FormulaKind::Dynamic {
            return false;
        }
        if self
            .spill_range(key)
            .is_some_and(|range| !range.is_single())
            || self.value(key) == Value::Error(ErrorKind::Spill)
        {
            return true;
        }
        let mut array = false;
        formula.expr.visit(&mut |node| {
            array |= match node {
                Expr::Spill(_) | Expr::Invoke(..) => true,
                Expr::Call(name, _) => RETURNS_ARRAY.contains(&name.as_str()),
                _ => false,
            };
        });
        array || self.mark((*formula.expr).clone(), Need::Scalar, key.sheet) != *formula.expr
    }

    fn mark(&self, expr: Expr, need: Need, sheet: SheetId) -> Expr {
        let each = |arguments: Vec<Expr>, need: &dyn Fn(usize) -> Need| -> Vec<Expr> {
            arguments
                .into_iter()
                .enumerate()
                .map(|(index, argument)| self.mark(argument, need(index), sheet))
                .collect()
        };
        let scalar = |expr: Box<Expr>| Box::new(self.mark(*expr, Need::Scalar, sheet));
        match expr {
            Expr::Unary(op, inner) => Expr::Unary(op, scalar(inner)),
            Expr::Percent(inner) => Expr::Percent(scalar(inner)),
            Expr::Paren(inner) => Expr::Paren(Box::new(self.mark(*inner, need, sheet))),
            Expr::Binary(op, left, right)
                if !matches!(
                    op,
                    BinaryOp::Range | BinaryOp::Intersection | BinaryOp::Union
                ) =>
            {
                Expr::Binary(op, scalar(left), scalar(right))
            }
            Expr::Call(name, arguments) => {
                let returns_reference = matches!(name.as_str(), "INDEX" | "OFFSET" | "INDIRECT");
                let arguments = match name.as_str() {
                    "LET" | "LAMBDA" => arguments,
                    "IF" | "CHOOSE" => each(arguments, &|index| {
                        if index == 0 { Need::Scalar } else { need }
                    }),
                    _ => each(arguments, &|index| match functions::find(&name) {
                        Some(spec) if spec.class(index) != Class::Scalar => Need::Whole,
                        Some(_) => Need::Scalar,
                        None if functions::is_implemented(&name) => Need::Scalar,
                        None => Need::Whole,
                    }),
                };
                let call = Expr::Call(name, arguments);
                if returns_reference && need == Need::Scalar {
                    Expr::Implicit(Box::new(call))
                } else {
                    call
                }
            }
            other if need == Need::Scalar && self.covers_many(&other, sheet) => {
                Expr::Implicit(Box::new(other))
            }
            other => other,
        }
    }

    /// Может ли выражение дать больше одной ячейки.
    fn covers_many(&self, expr: &Expr, sheet: SheetId) -> bool {
        match expr {
            Expr::Reference(reference) => reference.end.is_some(),
            Expr::Structured(_) => true,
            Expr::Binary(BinaryOp::Range | BinaryOp::Intersection, ..) => true,
            Expr::Name { sheets: None, name } => self
                .find_name(name, sheet)
                .is_some_and(|defined| self.covers_many(&defined.expr, sheet)),
            _ => false,
        }
    }
}
