//! Формулы абзаца Word.

use std::ops::Range;

use ro_i18n::{Phrase, tr};
use ro_writer::{Document, EditError, EquationPlace, OBJECT, Paragraph, Position, Selection};

use super::message;
use super::writer::{part, single};
use crate::scratch::Scratch;
use crate::{Change, CommandError, ErrorCode};

pub(super) fn set(
    scratch: &mut Scratch<Document>,
    at: &str,
    latex: &str,
    number: Option<usize>,
) -> Result<Vec<Change>, CommandError> {
    let id = single(scratch.model(), at)?;
    let found: Vec<(EquationPlace, String)> = scratch
        .model()
        .equations(id)
        .map(|(place, object)| (place, object.label.clone()))
        .collect();
    let count = found.len();
    let index = match number {
        None if count > 1 => {
            return Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
                tr!(
                    language,
                    "формул в абзаце: {count}, укажите номер в number",
                    "equations in the paragraph: {count}, give the one you need in number"
                )
            }));
        }
        number => number.unwrap_or(1).checked_sub(1),
    };
    let found = index.and_then(|index| found.into_iter().nth(index));
    let (place, before) =
        found.ok_or_else(|| CommandError::new(ErrorCode::NotFound, &EditError::NoEquation))?;
    let edit = scratch.model().set_equation(place, latex);
    let edit = edit.map_err(|error| match error {
        EditError::ProtectedEquation | EditError::ProtectedObject { .. } => {
            CommandError::new(ErrorCode::Unsupported, &error)
        }
        error => message(&error),
    })?;
    scratch.commit(edit)?;
    let mut equations = scratch.model().equations(id);
    let after = equations.find(|(known, _)| *known == place);
    Ok(vec![Change {
        at: id.to_string(),
        before,
        after: after
            .map(|(_, object)| object.label.clone())
            .unwrap_or_default(),
        ..Change::default()
    }])
}

/// Ставит формулу после `find` или в конец абзаца.
pub(super) fn insert(
    scratch: &mut Scratch<Document>,
    at: &str,
    latex: &str,
    find: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let id = single(scratch.model(), at)?;
    let end = part(scratch.model(), id, find)?.end;
    let place = Selection::caret(Position::new(id, end));
    let edit = scratch.model().insert_equation(&place, latex);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    let head = scratch.model().paragraph(id).map_err(|e| message(&e))?;
    let number = head.text()[..end].matches(OBJECT).count();
    let after = head.content.objects().get(number);
    Ok(vec![Change {
        at: id.to_string(),
        after: after.map(|object| object.label.clone()).unwrap_or_default(),
        ..Change::default()
    }])
}

/// Новый текст абзаца не должен стереть формулу: в ответе `read` её в тексте
/// нет, и агент о потере не узнает.
pub(super) fn check_kept(paragraph: &Paragraph, range: &Range<usize>) -> Result<(), CommandError> {
    let content = paragraph.content.slice(range.clone());
    let content = content.map_err(|e| message(&e))?;
    let is_lost = content.objects().iter().any(|o| o.equation.is_some());
    match is_lost {
        true => Err(CommandError::new(
            ErrorCode::Unsupported,
            &Phrase::new(
                "новый текст удалил бы формулу, меняйте части абзаца через replace_text",
                "the new text would delete an equation, change parts of the paragraph with replace_text",
            ),
        )),
        false => Ok(()),
    }
}
