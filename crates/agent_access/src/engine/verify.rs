//! Независимая проверка записанного файла.

use std::sync::Arc;

use ro_commands::{compare, warnings};
use ro_documents::part_changes;

use super::checks::check;
use super::source::Source;
use super::{Engine, Scope};
use crate::Failure;
use crate::contract::{Checked, Preserved, VerifyRequest, VerifyResult};

const MAX_DIFFERENCES: usize = 100;

impl Engine {
    /// Файл всегда разбирается заново, даже если недавно был открыт.
    pub(super) fn verify(
        &self,
        request: &VerifyRequest,
        scope: Scope,
    ) -> Result<VerifyResult, Failure> {
        let result = self.open(&request.path, scope)?;
        let checked = check(&result.document, request.expect.as_deref(), scope)?;
        let (mut differences, mut preserved, mut is_truncated) = (None, None, false);
        if let Some(path) = &request.source {
            let source = self.open(path, scope)?;
            if source.document.kind() != result.document.kind() {
                return Err(Failure::invalid(
                    "исходник и копия разных видов",
                    "the source and the copy are of different kinds",
                ));
            }
            let mut found = compare(&source.document, &result.document, scope.language)?;
            is_truncated = found.len() > MAX_DIFFERENCES;
            found.truncate(MAX_DIFFERENCES);
            differences = Some(found);
            // У другого формата общих с копией частей нет.
            if source.document.origin().is_some() || result.document.origin().is_some() {
                return Ok(VerifyResult {
                    differences,
                    differences_truncated: is_truncated,
                    ..summary(&result, checked, scope)
                });
            }
            let (before, after) = (Arc::clone(&source.bytes), Arc::clone(&result.bytes));
            let kind = result.document.kind();
            let parts = part_changes(kind, &before, &after, self.settings.limits)?;
            preserved = Some(Preserved {
                unchanged_parts: parts.unchanged,
                changed_parts: parts.changed,
                added_parts: parts.added,
                removed_parts: parts.removed,
            });
        }
        Ok(VerifyResult {
            differences,
            differences_truncated: is_truncated,
            preserved,
            ..summary(&result, checked, scope)
        })
    }
}

fn summary(result: &Source, checked: Vec<Checked>, scope: Scope) -> VerifyResult {
    VerifyResult {
        path: result.path.to_string_lossy().into_owned(),
        kind: result.document.kind().id().to_owned(),
        revision: result.revision.to_string(),
        ok: checked.iter().all(|checked| checked.ok),
        checked,
        differences: None,
        differences_truncated: false,
        preserved: None,
        warnings: warnings(&result.document, scope.language),
    }
}
