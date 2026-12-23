//! Рассылка: документ с полями и строки таблицы дают новые файлы.

use ro_commands::{ErrorCode, warnings};
use ro_i18n::tr;
use ro_merge::{MergeError, Table, merge};
use ro_storage::{Fingerprint, StorageError};

use super::export::{LOSSES, pictures, write_all};
use super::source::expect_revision;
use super::{Call, Engine, Event, Scope};
use crate::Failure;
use crate::contract::{MergeRequest, MergeResult, MergedFile};

/// Больше путей в ответе агенту не нужно: имена строятся по одному правилу.
const MAX_FILES: usize = 100;

impl Engine {
    pub(super) fn merge(
        &self,
        request: &MergeRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<MergeResult, Failure> {
        let target = self.settings.access.writable(&request.output)?;
        let source = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &source.revision, Vec::new)?;
        let data = self.view(&request.data, scope)?;
        expect_revision(request.data_revision.as_deref(), &data.revision, Vec::new)?;
        let table = Table::read(&data.document, request.at.as_deref(), scope.language)?;
        let name = tr!(scope.language, "документ", "document");
        let progress = |done: usize, total: usize| {
            (call.report)(Event::Step {
                done,
                total,
                name: &name,
            });
        };
        let own = ro_export::Source::new(
            (*source.document).clone(),
            Some(&source.path),
            pictures(self.settings.access.clone()),
        );
        let outcome = merge(
            &own,
            &table,
            &target,
            scope.language,
            call.cancel,
            &progress,
        )?;
        // Имена составлены из данных, поэтому границы проверяются заново.
        let targets = outcome.files.iter();
        let targets =
            targets.map(|file| self.settings.access.writable(&file.path.to_string_lossy()));
        let targets = targets.collect::<Result<Vec<_>, _>>()?;
        if let Some(taken) = targets
            .iter()
            .find(|path| **path == source.path || **path == data.path)
        {
            return Err(StorageError::Exists(taken.clone()).into());
        }
        let bytes: Vec<&[u8]> = outcome.files.iter().map(|file| &*file.bytes).collect();
        let is_repeated = self.is_written(&targets, &bytes)?;
        if !is_repeated {
            self.settings.access.create_folder(&target)?;
            // Последняя возможность остановиться: дальше файлы уже видны.
            call.cancel.check()?;
            write_all(&targets, &bytes, &source.path)?;
        }
        let files = targets.iter().zip(&outcome.files).take(MAX_FILES);
        let files = files.map(|(path, file)| MergedFile {
            path: path.to_string_lossy().into_owned(),
            record: file.record,
            revision: Fingerprint::of(&file.bytes).to_string(),
            size: file.bytes.len() as u64,
        });
        let losses = outcome.has_losses.then(|| LOSSES.get(scope.language));
        Ok(MergeResult {
            source: source.path.to_string_lossy().into_owned(),
            source_revision: source.revision.to_string(),
            data: data.path.to_string_lossy().into_owned(),
            data_revision: data.revision.to_string(),
            count: targets.len(),
            files: files.collect(),
            files_truncated: targets.len() > MAX_FILES,
            missing: outcome.missing,
            repeated: is_repeated,
            warnings: losses
                .into_iter()
                .map(str::to_owned)
                .chain(warnings(&source.document, scope.language))
                .collect(),
        })
    }
}

impl From<MergeError> for Failure {
    fn from(error: MergeError) -> Self {
        let code = match error {
            MergeError::Document(error) => return error.into(),
            MergeError::Export(error) => return error.into(),
            MergeError::Cancelled => ErrorCode::Cancelled,
            MergeError::NotWriter | MergeError::NotTable | MergeError::Edit(_) => {
                ErrorCode::Unsupported
            }
            _ => ErrorCode::InvalidRequest,
        };
        Self::new(code, &error)
    }
}
