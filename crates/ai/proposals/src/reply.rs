//! Разбор ответа модели.

use ro_ai_context::Context;
use ro_calc::{Cell, Formula, FormulaKind};
use ro_commands::Edit;
use ro_documents::DocumentKind;
use ro_i18n::Language;
use serde_json::Value;

use crate::ProposalError;
use crate::contract::is_allowed;

/// Больше правок человек не проверит.
const MAX_EDITS: usize = 500;

pub(crate) struct Reply {
    pub answer: String,
    pub edits: Vec<Edit>,
}

/// Находит объект JSON. Модели без поддержки схемы окружают его пояснениями,
/// рассуждением или оградой кода.
fn object(text: &str) -> Option<Value> {
    let text = match text.rsplit_once("</think>") {
        Some((_, rest)) => rest,
        None => text,
    };
    if let Ok(value) = serde_json::from_str::<Value>(text.trim()) {
        return value.is_object().then_some(value);
    }
    let body = text.get(text.find('{')?..=text.rfind('}')?)?;
    serde_json::from_str::<Value>(body)
        .ok()
        .filter(Value::is_object)
}

pub(crate) fn parse(
    context: &Context,
    text: &str,
    language: Language,
) -> Result<Reply, ProposalError> {
    let mut reply = object(text).ok_or(ProposalError::NotJson)?;
    let answer = reply["answer"].as_str().unwrap_or_default().trim();
    let answer = answer.to_owned();
    let list = match reply["edits"].take() {
        Value::Null => Vec::new(),
        Value::Array(list) => list,
        _ => return Err(ProposalError::NotJson),
    };
    if list.len() > MAX_EDITS {
        return Err(ProposalError::TooMany);
    }
    let mut edits = Vec::new();
    for value in list {
        let name = value["op"].as_str().unwrap_or_default().to_owned();
        // Имя проверяется раньше полей: у незнакомой операции они любые.
        if !is_allowed(context, &name) {
            return Err(ProposalError::UnknownOperation(name));
        }
        let edit = serde_json::from_value(value);
        let edit = edit.map_err(|_| ProposalError::InvalidOperation(name))?;
        split(context.kind, edit, &mut edits);
    }
    edits
        .iter_mut()
        .for_each(|edit| translate_formulas(edit, language));
    Ok(Reply { answer, edits })
}

/// Абзац DOCX не содержит переводов строк. Лишние строки становятся новыми
/// абзацами после него.
fn split(kind: DocumentKind, edit: Edit, output: &mut Vec<Edit>) {
    match edit {
        Edit::SetText { at, text } if kind == DocumentKind::Writer => {
            let mut lines = text.trim_end().lines();
            let first = lines.next().unwrap_or_default().to_owned();
            let rest: Vec<&str> = lines.filter(|line| !line.trim().is_empty()).collect();
            let rest = (!rest.is_empty()).then(|| Edit::InsertAfter {
                at: at.clone(),
                text: rest.join("\n"),
                style: None,
            });
            output.push(Edit::SetText { at, text: first });
            output.extend(rest);
        }
        edit => output.push(edit),
    }
}

/// Модель пишет формулы по-английски, а ввод разбирается на языке окна.
fn translate_formulas(edit: &mut Edit, language: Language) {
    let Edit::SetCells { values, .. } = edit else {
        return;
    };
    for value in values.iter_mut().flatten() {
        let Value::String(text) = value else { continue };
        if !text.starts_with('=') {
            continue;
        }
        let formula = Formula::parse(
            text,
            Language::English,
            FormulaKind::Dynamic,
            Cell::default(),
        );
        // Если запись не английская, её разберёт обычная проверка правки.
        if let Ok(formula) = formula {
            *text = formula.display(language);
        }
    }
}

/// Порядок применения. Правки строк Markdown идут снизу вверх, чтобы номера
/// выше не сдвигались. Вставки после одного места применяются с последней:
/// каждая следующая встаёт перед предыдущей.
pub(crate) fn order(kind: DocumentKind, edits: &[&Edit]) -> Vec<usize> {
    let line = |edit: &Edit| -> usize {
        let at = match edit {
            Edit::SetText { at, .. } | Edit::InsertAfter { at, .. } | Edit::Delete { at } => at,
            _ => return 0,
        };
        match kind {
            DocumentKind::Markdown | DocumentKind::Latex => {
                let last = at.split(':').next_back().unwrap_or_default();
                last.trim().parse().unwrap_or(0)
            }
            _ => 0,
        }
    };
    let rank = |index: usize, edit: &Edit| match edit {
        Edit::InsertAfter { .. } | Edit::AddSlide { .. } => (0, usize::MAX - index),
        Edit::Delete { .. } => (2, index),
        _ => (1, index),
    };
    let mut indexes: Vec<usize> = (0..edits.len()).collect();
    indexes.sort_by_key(|index| {
        let edit = edits[*index];
        (std::cmp::Reverse(line(edit)), rank(*index, edit))
    });
    indexes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_is_found_inside_other_text() {
        for text in [
            r#"{"answer":"да"}"#,
            "```json\n{\"answer\":\"да\"}\n```",
            "<think>{ думаю }</think>\n{\"answer\":\"да\"}",
            "Вот ответ: {\"answer\":\"да\"} Готово.",
        ] {
            assert_eq!(object(text).unwrap()["answer"], "да", "{text}");
        }
        for text in ["", "нет", "[1]", "{\"answer\":", "}{"] {
            assert!(object(text).is_none(), "{text}");
        }
    }

    #[test]
    fn lines_are_changed_from_the_bottom() {
        let edit = |value: Value| serde_json::from_value::<Edit>(value).unwrap();
        let edits = [
            edit(serde_json::json!({"op": "set_text", "at": "2", "text": "x"})),
            edit(serde_json::json!({"op": "insert_after", "at": "5", "text": "a"})),
            edit(serde_json::json!({"op": "insert_after", "at": "5", "text": "b"})),
            edit(serde_json::json!({"op": "delete", "at": "4:5"})),
        ];
        let edits: Vec<&Edit> = edits.iter().collect();
        assert_eq!(order(DocumentKind::Markdown, &edits), [2, 1, 3, 0]);
        assert_eq!(order(DocumentKind::Writer, &edits), [2, 1, 0, 3]);
    }
}
