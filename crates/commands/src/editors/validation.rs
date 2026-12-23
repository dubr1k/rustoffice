//! Проверка данных XLSX для CLI и MCP.

use ro_calc::{CellKey, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    Comparison, Criterion, Message, Quantity, Severity, Validation, Workbook, list_source,
    rule_formula, validation_limit,
};
use serde_json::{Value, json};

use super::conditional::area;
use super::message;
use super::sheets::resolve;
use crate::scratch::Scratch;
use crate::validation::{Allow, Compare, OnError, ValidationEdit};
use crate::{Change, CommandError};

/// Столько вариантов списка показывает сводка книги.
const MAX_CHOICES: usize = 50;

fn invalid(russian: &'static str, english: &'static str) -> CommandError {
    CommandError::invalid(&Phrase::new(russian, english))
}

pub(super) fn set(
    scratch: &mut Scratch<Workbook>,
    edit: &ValidationEdit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, &edit.at)?;
    let is_list = edit.allow == Allow::List;
    if !is_list && (!edit.items.is_empty() || edit.arrow.is_some()) {
        return Err(invalid(
            "items и arrow нужны только списку",
            "items and arrow belong to a list only",
        ));
    }
    let criterion = criterion(edit, book, language)?;
    let on_error = edit.on_error.unwrap_or_default();
    let own = Validation {
        skips_blank: edit.allow_blank.unwrap_or(true),
        prompt: Message {
            title: edit.prompt_title.clone(),
            text: edit.prompt.clone(),
        },
        alert: Message {
            title: edit.error_title.clone(),
            text: edit.error.clone(),
        },
        severity: match on_error {
            OnError::Stop | OnError::Ignore => Severity::Stop,
            OnError::Warn => Severity::Warning,
            OnError::Inform => Severity::Information,
        },
        shows_alert: on_error != OnError::Ignore,
        ..Validation::new(vec![range], criterion)
    };
    let before = summary(book, sheet, range, language);
    let action = book.set_validation(sheet, own);
    scratch.commit(action.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: edit.at.clone(),
        before,
        after: summary(scratch.model(), sheet, range, language),
        ..Change::default()
    }])
}

pub(super) fn remove(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    // Имя листа снимает проверку и с пустых ячеек.
    let range = area(book, at, range);
    let before = summary(book, sheet, range, language);
    let action = book.clear_validations(sheet, range);
    scratch.commit(action.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: summary(scratch.model(), sheet, range, language),
        ..Change::default()
    }])
}

fn criterion(
    edit: &ValidationEdit,
    book: &Workbook,
    language: Language,
) -> Result<Criterion, CommandError> {
    let value = || {
        let missing = || {
            invalid(
                "для этой проверки нужно value",
                "this validation needs value",
            )
        };
        edit.value.as_deref().ok_or_else(missing)
    };
    let quantity = match edit.allow {
        Allow::Any => return Ok(Criterion::Any),
        Allow::Formula => {
            let formula = rule_formula(value()?, language);
            return formula
                .map(Criterion::Formula)
                .map_err(|error| message(&error));
        }
        Allow::List => {
            let source = match (&edit.value, edit.items.is_empty()) {
                (Some(text), true) if text.trim_start().starts_with('=') => {
                    list_source(text, language)
                }
                // Точка с запятой внутри варианта разделителем не считается.
                (None, false) if !edit.items.iter().any(|item| item.contains([';', '\n'])) => {
                    list_source(&(edit.items.join("\n") + "\n"), language)
                }
                _ => {
                    return Err(invalid(
                        "списку нужны items без точек с запятой или value вида =A1:A5",
                        "a list needs items without semicolons or a value such as =A1:A5",
                    ));
                }
            };
            return Ok(Criterion::List {
                source: source.map_err(|error| message(&error))?,
                has_arrow: edit.arrow.unwrap_or(true),
            });
        }
        Allow::Whole => Quantity::Whole,
        Allow::Decimal => Quantity::Decimal,
        Allow::Date => Quantity::Date,
        Allow::Time => Quantity::Time,
        Allow::Length => Quantity::Length,
    };
    let comparison = match edit.compare.unwrap_or_default() {
        Compare::Between => Comparison::Between,
        Compare::NotBetween => Comparison::NotBetween,
        Compare::Equal => Comparison::Equal,
        Compare::NotEqual => Comparison::NotEqual,
        Compare::Greater => Comparison::Greater,
        Compare::Less => Comparison::Less,
        Compare::GreaterOrEqual => Comparison::GreaterOrEqual,
        Compare::LessOrEqual => Comparison::LessOrEqual,
    };
    let today = book.book.environment.now;
    let limit =
        |text: &str| validation_limit(text, language, today).map_err(|error| message(&error));
    let second = match (comparison.is_pair(), edit.value2.as_deref()) {
        (true, Some(text)) => Some(limit(text)?),
        (false, None) => None,
        (true, None) => {
            return Err(invalid(
                "для between и not_between нужно value2",
                "between and not_between need value2",
            ));
        }
        (false, Some(_)) => {
            return Err(invalid(
                "value2 нужно только between и not_between",
                "only between and not_between take value2",
            ));
        }
    };
    Ok(Criterion::Limits {
        quantity,
        comparison,
        first: limit(value()?)?,
        second,
    })
}

fn summary(book: &Workbook, sheet: SheetId, range: ro_calc::Range, language: Language) -> String {
    let known = book.validations(sheet).iter();
    let lines: Vec<String> = known
        .filter(|own| own.touches(range))
        .map(|own| format!("{}: {}", own.area(), own.describe(language)))
        .collect();
    lines.join("; ")
}

/// Проверки листа для сводки книги.
pub(super) fn details(book: &Workbook, sheet: SheetId, language: Language) -> Option<Value> {
    let known = book.validations(sheet).iter().map(|own| {
        let mut item = json!({
            "at": own.area(),
            "condition": own.describe(language),
            "allow_blank": own.skips_blank,
            "on_error": match (own.shows_alert, own.severity) {
                (false, _) => "ignore",
                (true, Severity::Stop) => "stop",
                (true, Severity::Warning) => "warn",
                (true, Severity::Information) => "inform",
            },
        });
        let texts = [
            ("prompt_title", &own.prompt.title),
            ("prompt", &own.prompt.text),
            ("error_title", &own.alert.title),
            ("error", &own.alert.text),
        ];
        for (name, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
            item[name] = text.as_str().into();
        }
        if matches!(own.criterion, Criterion::List { .. }) {
            // У списка с относительной ссылкой варианты первой ячейки.
            let choices = book.choices(CellKey::new(sheet, own.corner()), language);
            let texts = choices.iter().take(MAX_CHOICES);
            item["items"] = texts.map(|choice| choice.text.as_str()).collect();
            if choices.len() > MAX_CHOICES {
                item["items_total"] = choices.len().into();
            }
        }
        item
    });
    let known: Vec<Value> = known.collect();
    (!known.is_empty()).then(|| known.into())
}
