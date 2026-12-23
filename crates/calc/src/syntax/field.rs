//! Обращение к полю через точку: `A2.Team`, `A2.[Start date]`.
//!
//! Внутри это вызов FIELDVALUE: у него есть описанная запись в файле, а даёт
//! он то же самое.

use super::ast::Expr;

const FUNCTION: &str = "FIELDVALUE";

pub(crate) fn field(value: Expr, name: &str) -> Expr {
    Expr::Call(FUNCTION.into(), vec![value, Expr::Text(name.to_owned())])
}

/// Последовательное чтение: `Lead.Location` — поле поля.
pub(crate) fn path(value: Expr, names: &str) -> Expr {
    names.split('.').fold(value, field)
}

/// Делит вызов на значение и имя поля.
pub(crate) fn split(expr: &Expr) -> Option<(&Expr, &str)> {
    match expr {
        Expr::Call(function, arguments) if function == FUNCTION => match &arguments[..] {
            [value, Expr::Text(name)] if !name.is_empty() => Some((value, name)),
            _ => None,
        },
        _ => None,
    }
}

/// Имя поля без скобок: первая буква и дальше буквы, цифры, подчёркивания.
pub(super) fn is_simple(name: &str) -> bool {
    name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}
