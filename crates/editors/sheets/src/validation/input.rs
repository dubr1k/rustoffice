//! Границы и списки в том виде, в каком их набирает пользователь.

use ro_calc::Value;
use ro_calc::syntax::Expr;
use ro_i18n::{Language, Phrase};

use super::Quantity;
use crate::references::parse;
use crate::{EditError, NumberFormat, operand, operand_text, rule_formula};

const NOT_NUMBER: Phrase = Phrase::new(
    "граница проверки — число, дата, время или формула со знаком равенства",
    "a validation limit is a number, a date, a time or a formula with an equals sign",
);
const EMPTY: Phrase = Phrase::new(
    "перечислите варианты списка или укажите диапазон, например =A1:A5",
    "enter the list items or a range such as =A1:A5",
);
const COMMA: Phrase = Phrase::new(
    "в перечне вариант не может содержать запятую. Запишите варианты в ячейки и укажите их диапазон",
    "a listed item cannot contain a comma. Put the items in cells and give their range",
);

/// Граница проверки. `today` нужен датам без года.
pub fn validation_limit(text: &str, language: Language, today: f64) -> Result<String, EditError> {
    let limit = operand(text, language, today)?;
    let is_number = match parse(&limit) {
        Some(Expr::Text(_) | Expr::Bool(_) | Expr::Error(_)) | None => false,
        Some(_) => true,
    };
    is_number
        .then_some(limit)
        .ok_or(EditError::Rule(NOT_NUMBER))
}

/// Как показать границу: дату датой, время временем.
pub fn validation_limit_text(text: &str, quantity: Quantity, language: Language) -> String {
    let code = match quantity {
        Quantity::Date => NumberFormat::DATE,
        Quantity::Time => NumberFormat::TIME,
        _ => return operand_text(text, language),
    };
    match parse(text) {
        Some(Expr::Number(number)) => {
            let code = match quantity == Quantity::Date && number.fract() != 0.0 {
                true => NumberFormat::DATE_TIME,
                false => code,
            };
            let format = NumberFormat::new(code);
            format.render(&Value::Number(number), language, false).text
        }
        _ => operand_text(text, language),
    }
}

/// Источник списка: формула со знаком равенства или сами варианты. Их
/// разделяют переводы строк и точки с запятой, а без них — запятые.
pub fn list_source(text: &str, language: Language) -> Result<String, EditError> {
    let text = text.trim();
    if text.starts_with('=') {
        return rule_formula(text, language);
    }
    let has_marks = text.contains(['\n', ';']);
    let items: Vec<&str> = text
        .split(|c| match has_marks {
            true => c == '\n' || c == ';',
            false => c == ',',
        })
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();
    if items.is_empty() {
        return Err(EditError::Rule(EMPTY));
    }
    if items.iter().any(|item| item.contains(',')) {
        return Err(EditError::Rule(COMMA));
    }
    Ok(format!("\"{}\"", items.join(",").replace('"', "\"\"")))
}
