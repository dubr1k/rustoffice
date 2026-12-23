//! Сравнение и объединение двух DOCX в новый файл с исправлениями.

use ro_commands::{ErrorCode, warnings};
use ro_documents::{Joining, OpenDocument, zoned_stamp};
use ro_storage::{StorageError, write_copy};

use super::source::expect_revision;
use super::{Call, Engine, Scope};
use crate::Failure;
use crate::contract::{CompareRequest, CompareResult};

impl Engine {
    pub(super) fn compare(
        &self,
        request: &CompareRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<CompareResult, Failure> {
        let kind = match &request.mode {
            None => Joining::Compare,
            Some(mode) => Joining::from_id(mode).ok_or_else(|| {
                Failure::invalid(
                    "поле mode: compare или combine",
                    "field mode: compare or combine",
                )
            })?,
        };
        let target = self.settings.access.writable(&request.output)?;
        if std::fs::symlink_metadata(&target).is_ok() {
            return Err(StorageError::Exists(target).into());
        }
        let first = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &first.revision, Vec::new)?;
        let second = self.view(&request.with, scope)?;
        expect_revision(request.with_revision.as_deref(), &second.revision, Vec::new)?;
        let author = request.author.as_deref().unwrap_or_default();
        let joined = first
            .document
            .joined(&second.document, kind, author, zoned_stamp(0))?;
        let (joined, losses) = joined;
        let extension = target.extension().unwrap_or_default().to_string_lossy();
        if extension.to_lowercase() != joined.plain_extension() {
            let own = joined.plain_extension();
            return Err(Failure::with(ErrorCode::InvalidRequest, |language| {
                ro_i18n::tr!(
                    language,
                    "имя в output должно оканчиваться на .{own}",
                    "the name in output must end with .{own}"
                )
            }));
        }
        let bytes = joined.write_as(joined.plain_extension())?;
        let (insertions, deletions) = match &joined {
            OpenDocument::Writer(opened) => opened.session.model().count_revisions(),
            _ => (0, 0),
        };
        self.settings.access.create_folder(&target)?;
        // Последняя возможность остановиться: дальше файл уже виден.
        call.cancel.check()?;
        let stored = write_copy(&target, &bytes, &first.path)?;
        let notes = losses.notes().into_iter();
        Ok(CompareResult {
            path: stored.path.to_string_lossy().into_owned(),
            revision: stored.revision.to_string(),
            size: stored.size,
            source_revision: first.revision.to_string(),
            with_revision: second.revision.to_string(),
            insertions,
            deletions,
            warnings: notes
                .map(|note| note.get(scope.language).to_owned())
                .chain(warnings(&joined, scope.language))
                .collect(),
        })
    }
}
