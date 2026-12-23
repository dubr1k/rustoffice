//! Подбор параметра и сценарии для CLI и MCP.

use ro_calc::syntax::FormulaLocale;
use ro_calc::{CellKey, SheetId, Value};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{Goal, Scenario, Workbook};
use serde_json::{Value as Json, json};

use super::message;
use super::sheet_list::named;
use super::sheets::resolve;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, ErrorCode};

fn cell(book: &Workbook, at: &str) -> Result<CellKey, CommandError> {
    let (sheet, range) = resolve(book, at)?;
    let key = CellKey::new(sheet, range.start);
    let is_cell = range.is_single();
    is_cell
        .then_some(key)
        .ok_or_else(|| CommandError::unknown_address(at))
}

fn shown(value: &Value, language: Language) -> String {
    match value {
        Value::Blank => language.pick("пусто", "blank").to_owned(),
        Value::Number(number) => {
            let decimal = language.decimal().to_string();
            number.to_string().replace('.', &decimal)
        }
        Value::Bool(flag) => language.boolean(*flag).to_owned(),
        Value::Text(text) => text.to_string(),
        Value::Error(kind) => kind.code().to_owned(),
        _ => String::new(),
    }
}

fn plain(value: &Value) -> Json {
    match value {
        Value::Number(number) => json!(number),
        Value::Bool(flag) => json!(flag),
        Value::Text(text) => json!(&**text),
        Value::Error(kind) => json!(kind.code()),
        _ => Json::Null,
    }
}

/// Сценарии листа для оглавления книги.
pub(super) fn details(book: &Workbook, sheet: SheetId) -> Option<Json> {
    let all = book.shown_scenarios(sheet).map(|own| {
        let cells = own.cells.iter();
        let cells = cells.map(|(cell, value)| (cell.to_string(), plain(value)));
        let cells: serde_json::Map<String, Json> = cells.collect();
        let mut item = json!({"name": own.name, "cells": cells});
        if !own.comment.is_empty() {
            item["comment"] = own.comment.clone().into();
        }
        item
    });
    let all: Vec<Json> = all.collect();
    (!all.is_empty()).then(|| all.into())
}

fn summary(own: Option<&Scenario>, language: Language) -> String {
    let Some(own) = own else {
        return String::new();
    };
    let cells = own.cells.iter();
    let cells = cells.map(|(cell, value)| format!("{cell} = {}", shown(value, language)));
    let cells: Vec<String> = cells.collect();
    format!("{}: {}", own.name, cells.join("; "))
}

fn seek(
    scratch: &mut Scratch<Workbook>,
    (at, wanted, input): (&str, f64, &str),
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let goal = Goal {
        target: cell(book, at)?,
        wanted,
        input: cell(book, input)?,
    };
    let found = book.seek_goal(goal, &|| false);
    let found = found.map_err(|error| message(&error))?;
    let number = |value: f64| shown(&Value::Number(value), language);
    let (place, reached) = (number(found.input), number(found.reached));
    if !found.is_exact {
        return Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "нужный результат не найден. Ближайший — {reached} при {input} = {place}",
                "the wanted result was not found. The closest is {reached} with {input} = {place}"
            )
        }));
    }
    let before = shown(&book.book.value(goal.input), language);
    let edit = book.reach_goal(goal, found);
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: scratch.model().address(goal.input),
        before,
        after: format!("{place} ({at} = {reached})"),
        ..Change::default()
    }])
}

fn values(rows: &[Vec<Json>]) -> Result<Vec<Value>, CommandError> {
    let read = |value: &Json| {
        Ok(match value {
            Json::Null => Value::Blank,
            Json::Bool(flag) => Value::Bool(*flag),
            Json::Number(number) => Value::number(number.as_f64().unwrap_or(f64::NAN)),
            Json::String(text) if !text.starts_with('=') => Value::text(text),
            _ => {
                return Err(CommandError::invalid(&Phrase::new(
                    "в сценарии хранятся числа, текст и логические значения, но не формулы",
                    "a scenario holds numbers, text and logical values, not formulas",
                )));
            }
        })
    };
    rows.iter().flatten().map(read).collect()
}

fn report(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    results: &[String],
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let sheet = named(book, at)?;
    let mut keys = Vec::new();
    for place in results {
        // Адрес без листа относится к листу со сценариями.
        let found = book.parse_range(place, sheet);
        let (home, range) = match found {
            Some(found) => found,
            None => resolve(book, place)?,
        };
        keys.extend(range.cells().take(64).map(|cell| CellKey::new(home, cell)));
    }
    let known: Vec<SheetId> = book.layouts.iter().map(|own| own.id).collect();
    let edit = book.scenario_report(sheet, &keys);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let book = scratch.model();
    let mut sheets = book.book.sheets().iter();
    let made = sheets.find(|own| !known.contains(&own.id));
    let change = made.map(|own| Change {
        at: ro_calc::syntax::quote_sheet(&own.name).to_string(),
        after: own.name.clone(),
        ..Change::default()
    });
    Ok(change.into_iter().collect())
}

pub(super) fn apply(
    scratch: &mut Scratch<Workbook>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, name, done) = match edit {
        Edit::GoalSeek { at, value, input } => {
            return seek(scratch, (at, *value, input), language);
        }
        Edit::ScenarioReport { at, results } => return report(scratch, at, results),
        Edit::SetScenario {
            at,
            name,
            values: rows,
            text,
        } => {
            let place = resolve(book, at)?;
            let rows = rows.as_deref().map(values).transpose()?;
            let done = book.set_scenario(place, name, rows, text.as_deref());
            (place.0, name, done)
        }
        Edit::ShowScenario { at, name } => {
            let sheet = named(book, at)?;
            (sheet, name, book.show_scenario(sheet, name))
        }
        Edit::RemoveScenario { at, name } => {
            let sheet = named(book, at)?;
            (sheet, name, book.remove_scenario(sheet, name))
        }
        _ => return Ok(Vec::new()),
    };
    let done = done.map_err(|error| message(&error))?;
    if let Edit::ShowScenario { .. } = edit {
        let own = book.scenario(sheet, name);
        let cells = own.map(|own| own.cells.clone()).unwrap_or_default();
        let changes = cells.into_iter().map(|(cell, value)| {
            let key = CellKey::new(sheet, cell);
            Change {
                at: book.address(key),
                before: shown(&book.book.value(key), language),
                after: shown(&value, language),
                ..Change::default()
            }
        });
        let changes = changes.filter(|own| own.before != own.after).collect();
        scratch.commit(done)?;
        return Ok(changes);
    }
    let before = summary(book.scenario(sheet, name), language);
    scratch.commit(done)?;
    let book = scratch.model();
    let home = book.book.sheet(sheet).map_or("", |own| own.name.as_str());
    Ok(vec![Change {
        at: ro_calc::syntax::quote_sheet(home).to_string(),
        before,
        after: summary(book.scenario(sheet, name), language),
        ..Change::default()
    }])
}
