//! Проверка правописания.

use ro_commands::{Hints, misspellings};
use ro_spelling::Own;

use super::portion::{Portion, limit, reserve_cursor};
use super::source::expect_revision;
use super::{Engine, Scope};
use crate::Failure;
use crate::contract::{SpellingMistake, SpellingRequest, SpellingResult};
use crate::cursor::Cursor;

impl Engine {
    pub(super) fn spelling(
        &self,
        request: &SpellingRequest,
        scope: Scope,
    ) -> Result<SpellingResult, Failure> {
        let bytes = limit(request.max_bytes)?;
        let view = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &view.revision, Vec::new)?;
        let at = request.at.as_deref();
        let accepted = Own::new(request.ignore.iter().flatten().cloned());
        // Продолжение с другими словами показало бы не те ошибки.
        let ignored = accepted.iter().collect::<Vec<_>>().join("\n");
        let query = [
            "spelling",
            at.unwrap_or_default(),
            &ignored,
            scope.language.tag(),
        ];
        let start = Cursor::resume(request.cursor.as_deref(), &view.revision, &query)?;
        let mut answer = SpellingResult {
            path: view.path.to_string_lossy().into_owned(),
            revision: view.revision.to_string(),
            mistakes: Vec::new(),
            truncated: true,
            next_cursor: Some(reserve_cursor(&view.revision, &query)),
        };
        let mut portion = Portion::new(start, bytes, &answer)?;
        let mut hints = Hints::default();
        misspellings(
            &view.document,
            at,
            scope.language,
            &accepted,
            &mut |found| {
                portion.push(|_, _| {
                    let suggestions = hints.of(&found.word);
                    let mistake = SpellingMistake {
                        at: found.at,
                        word: found.word,
                        occurrence: found.occurrence,
                        context: found.context,
                        suggestions,
                    };
                    (mistake, None)
                })
            },
        )?;
        (answer.mistakes, answer.next_cursor) = portion.finish(&view.revision, &query)?;
        answer.truncated = answer.next_cursor.is_some();
        Ok(answer)
    }
}
