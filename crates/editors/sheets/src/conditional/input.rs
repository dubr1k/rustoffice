//! Границы и формулы правил в том виде, в каком их набирает пользователь.

use ro_calc::syntax::{Expr, PrintStyle, UnaryOp, print};
use ro_calc::{Cell, Formula, FormulaKind, Value, coerce, general_text, link_specs};
use ro_i18n::{Language, Phrase};

use crate::references::parse;
use crate::{EditError, Entry, parse_entry};

/// Предел Excel для длины формулы.
const MAX_FORMULA: usize = 8192;

const EMPTY: Phrase = Phrase::new(
    "укажите значение или формулу правила",
    "enter a value or a formula for the rule",
);

const OUTSIDE: Phrase = Phrase::new(
    "правило не может ссылаться на другую книгу",
    "a rule cannot refer to another workbook",
);

/// Формула правила. Знак равенства необязателен. Адреса отсчитываются от
/// первой ячейки области.
pub fn rule_formula(text: &str, language: Language) -> Result<String, EditError> {
    let text = text.trim().trim_start_matches('=');
    if text.is_empty() || text.len() > MAX_FORMULA {
        return Err(EditError::Rule(EMPTY));
    }
    let text = format!("={text}");
    let formula = Formula::parse(&text, language, FormulaKind::Dynamic, Cell::default())?;
    let mut books = link_specs(&formula.expr).into_iter();
    // Номер связи бывает только у формулы, прочитанной из файла.
    if books.any(|book| book.parse::<usize>().is_err()) {
        return Err(EditError::Rule(OUTSIDE));
    }
    Ok(formula.for_file())
}

/// Граница сравнения: число, дата, текст или формула со знаком равенства.
/// `today` нужен датам без года.
pub fn operand(text: &str, language: Language, today: f64) -> Result<String, EditError> {
    match parse_entry(text.trim(), language, today) {
        Entry::Empty => Err(EditError::Rule(EMPTY)),
        Entry::Formula(text) => rule_formula(&text, language),
        Entry::Value { value, .. } => Ok(match value {
            Value::Number(number) => general_text(number),
            Value::Bool(flag) => if flag { "TRUE" } else { "FALSE" }.to_owned(),
            Value::Error(kind) => kind.code().to_owned(),
            other => {
                let text = coerce::to_text(&other, language).unwrap_or_default();
                format!("\"{}\"", text.replace('"', "\"\""))
            }
        }),
    }
}

/// Обратное действие: как показать границу в поле ввода.
pub fn operand_text(text: &str, language: Language) -> String {
    let Some(expr) = parse(text) else {
        return format!("={text}");
    };
    match &expr {
        Expr::Number(number) => coerce::localized_number(*number, language),
        Expr::Unary(UnaryOp::Minus, inner) if matches!(**inner, Expr::Number(_)) => {
            print(&expr, PrintStyle::display(language))
        }
        Expr::Text(text) => text.to_string(),
        _ => format!("={}", print(&expr, PrintStyle::display(language))),
    }
}
