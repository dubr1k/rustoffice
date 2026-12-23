//! Есть ли в формуле ссылки за пределы листа. Старые записи правил их не
//! допускают.

use ro_calc::Cell;
use ro_calc::syntax::{Expr, RangeRef, RefStyle, parse};
use ro_i18n::Language;

pub fn refers(text: &str) -> bool {
    let Ok(expr) = parse(text, Language::English, RefStyle::A1, Cell::new(0, 0)) else {
        return false;
    };
    let mut found = false;
    expr.transform(&mut |node| {
        found |= matches!(
            node,
            Expr::Reference(RangeRef {
                sheets: Some(_),
                ..
            }) | Expr::BrokenReference(Some(_))
                | Expr::Name {
                    sheets: Some(_),
                    ..
                }
        );
        node
    });
    found
}
