//! Перевод формул между OpenFormula и записью Excel.

pub(crate) mod address;
mod names;
mod read;
mod write;

use ro_calc::syntax::{Expr, PrintStyle, print, wrap_references};
use ro_calc::{Cell, Formula, FormulaKind};
use ro_i18n::Language;

/// Формула ячейки. `None` — её не удалось прочитать, остаётся значение.
pub(crate) fn cell(source: &str, kind: FormulaKind, cell: Cell) -> Option<Formula> {
    let formula = match source.split_once('=') {
        // Программы Microsoft пишут формулы сразу в записи Excel.
        Some(("msoxl:", text)) => Formula::parse(text, Language::English, kind, cell),
        Some(("of:" | "oooc:" | "", text)) => {
            Formula::parse(&read::text(text)?, Language::English, kind, cell)
        }
        _ => return None,
    };
    formula.ok()
}

/// Выражение условия или имени: английская запись Excel для ячейки `home`,
/// хотя относительные ссылки отсчитаны от `base`.
pub(crate) fn condition(source: &str, base: Cell, home: Cell) -> Option<String> {
    let source = source.trim();
    let source = source.strip_prefix("of:").unwrap_or(source);
    let text = read::text(source.strip_prefix('=').unwrap_or(source))?;
    let formula = Formula::parse(
        &text,
        Language::English,
        FormulaKind::Dynamic,
        Cell::default(),
    )
    .ok()?;
    let expr = match base == home {
        true => (*formula.expr).clone(),
        false => wrap_references(
            (*formula.expr).clone(),
            i64::from(home.row) - i64::from(base.row),
            i64::from(home.column) - i64::from(base.column),
        ),
    };
    // Правила листа хранят формулы так, как они лежат в файле XLSX.
    Some(print(&expr, PrintStyle::file()))
}

/// Записывает формулу, если она прочитается обратно такой же.
pub(crate) fn write(formula: &Formula) -> Option<String> {
    let source = write::expr(&formula.expr)?;
    let again = cell(&format!("of:={source}"), formula.kind, Cell::default())?;
    (again.source == formula.source).then(|| format!("of:={source}"))
}

/// То же для условия, записанного текстом Excel. Без `of:=`.
pub(crate) fn write_condition(text: &str) -> Option<String> {
    let formula = Formula::parse(
        text,
        Language::English,
        FormulaKind::Dynamic,
        Cell::default(),
    )
    .ok()?;
    write::expr(&plain(&formula.expr))
}

/// Содержимое имени: простой ли это диапазон и его запись.
pub(crate) fn write_name(formula: &Formula) -> Option<(bool, String)> {
    let expr = plain(&formula.expr);
    if let Expr::Reference(reference) = &expr
        && reference.sheets.is_some()
        && let Some(text) = address::reference(reference)
    {
        return Some((true, text));
    }
    Some((false, write::expr(&expr)?))
}

/// Выражение из записи Excel, в том числе объединение областей без скобок.
fn parse_plain(text: &str) -> Option<Expr> {
    let formula = Formula::parse(
        &format!("({text})"),
        Language::English,
        FormulaKind::Dynamic,
        Cell::default(),
    );
    match &*formula.ok()?.expr {
        Expr::Paren(inner) => Some((**inner).clone()),
        other => Some(other.clone()),
    }
}

/// Та же формула без записей, которые в OpenFormula лишние: `@` и `TRUE()`.
pub(crate) fn plain(expr: &Expr) -> Expr {
    expr.clone().transform(&mut |node| match node {
        Expr::Implicit(inner) => *inner,
        Expr::Call(name, arguments) if arguments.is_empty() => match name.as_str() {
            "TRUE" => Expr::Bool(true),
            "FALSE" => Expr::Bool(false),
            _ => Expr::Call(name, arguments),
        },
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(text: &str) -> Option<String> {
        let kind = FormulaKind::Legacy;
        let formula = Formula::parse(text, Language::English, kind, Cell::default()).unwrap();
        write(&formula)
    }

    fn back(text: &str) -> Option<String> {
        cell(text, FormulaKind::Legacy, Cell::default()).map(|formula| formula.source)
    }

    #[test]
    fn formulas_survive() {
        let pairs = [
            ("SUM(A1:B2,$C$3)", "of:=SUM([.A1:.B2];[.$C$3])"),
            (
                "'My sheet'!A1+Data!$B:$B",
                "of:=[$'My sheet'.A1]+[$Data.$B:.$B]",
            ),
            ("SUM(Jan:Mar!A1)", "of:=SUM([$Jan.A1:$Mar.A1])"),
            (
                "IF(A1,\"a;b\"\"\",TRUE)",
                "of:=IF([.A1];\"a;b\"\"\";TRUE())",
            ),
            ("SUM((A1,B1))", "of:=SUM(([.A1]~[.B1]))"),
            ("SUM({1,2;3,4})", "of:=SUM({1;2|3;4})"),
            ("CEILING(A1,2)", "of:=COM.MICROSOFT.CEILING([.A1];2)"),
            (
                "XLOOKUP(1,A:A,B:B)",
                "of:=COM.MICROSOFT.XLOOKUP(1;[.A:.A];[.B:.B])",
            ),
            ("CHIDIST(1,2)", "of:=LEGACY.CHIDIST(1;2)"),
            ("SUM(A1:C3 B2:D4)", "of:=SUM([.A1:.C3]![.B2:.D4])"),
        ];
        for (excel, open) in pairs {
            assert_eq!(there(excel).as_deref(), Some(open), "{excel}");
            assert_eq!(back(open).as_deref(), Some(excel), "{open}");
        }
    }

    #[test]
    fn foreign_forms_are_read() {
        assert_eq!(
            back("of:=SUM([.A1]~[.B1])").as_deref(),
            Some("SUM((A1,B1))")
        );
        assert_eq!(
            back("of:=FDIST(1;2;3)").as_deref(),
            Some("F.DIST(1,2,3,TRUE)")
        );
        assert_eq!(back("of:=1.5E+3 * [.A1]").as_deref(), Some("1500*A1"));
        assert_eq!(back("msoxl:=SUM(A1,2)").as_deref(), Some("SUM(A1,2)"));
        assert_eq!(back("of:=[.#REF!]+1").as_deref(), Some("#REF!+1"));
        assert_eq!(back("of:=['file:///a.ods'#$Sheet1.A1]"), None);
        assert_eq!(back("of:=(1"), None);
    }

    #[test]
    fn conditions_move_to_their_corner() {
        let own = condition("[.A1]>[.$B$1]", Cell::new(0, 0), Cell::new(2, 1));
        assert_eq!(own.as_deref(), Some("B3>$B$1"));
    }
}
