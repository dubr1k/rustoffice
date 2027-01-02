//! Разрешённые исходники вставок и их ревизии для проверки повторных запросов.

use ro_commands::{Edit, QueryInput};
use ro_documents::{read_picture, read_recording};
use ro_storage::{Fingerprint, read};

use super::source::expect_revision;
use super::{Call, Engine, Scope};
use crate::Failure;

/// Правки с прочитанными исходниками и отпечатки этих файлов: тот же путь с
/// другим содержимым — уже другая правка.
pub(crate) struct Loaded {
    pub edits: Vec<Edit>,
    pub revisions: Vec<Fingerprint>,
}

impl Engine {
    /// Для всех вставок действуют те же папки, что и для документов.
    pub(crate) fn load_inputs(
        &self,
        edits: &[Edit],
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<Loaded, Failure> {
        let mut edits = edits.to_vec();
        let mut revisions = Vec::new();
        for (index, edit) in edits.iter_mut().enumerate() {
            if let Edit::ImportSlides {
                presentation,
                source_revision,
                slides,
                ..
            } = edit
            {
                call.cancel.check()?;
                let source = self
                    .view(presentation, scope)
                    .map_err(|e| e.in_edit(index))?;
                expect_revision(Some(source_revision), &source.revision, || slides.clone())
                    .map_err(|e| e.in_edit(index))?;
                edit.attach_slides(&source.document)
                    .map_err(|e| Failure::from(e).in_edit(index))?;
                revisions.push(source.revision);
                continue;
            }
            if let Edit::ImportPages {
                document,
                source_revision,
                ..
            } = edit
            {
                call.cancel.check()?;
                let source = self.view(document, scope).map_err(|e| e.in_edit(index))?;
                expect_revision(Some(source_revision), &source.revision, Vec::new)
                    .map_err(|e| e.in_edit(index))?;
                edit.attach_pages(&source.document)
                    .map_err(|e| Failure::from(e).in_edit(index))?;
                revisions.push(source.revision);
                continue;
            }
            if let Edit::ImportCells {
                workbook,
                source_revision,
                ..
            }
            | Edit::UpdateLink {
                workbook,
                source_revision,
                ..
            } = edit
            {
                call.cancel.check()?;
                let source = self.view(workbook, scope).map_err(|e| e.in_edit(index))?;
                expect_revision(Some(source_revision), &source.revision, Vec::new)
                    .map_err(|e| e.in_edit(index))?;
                edit.attach_book(&source.path.to_string_lossy(), &source.document)
                    .map_err(|e| Failure::from(e).in_edit(index))?;
                revisions.push(source.revision);
                continue;
            }
            if let Edit::LoadQuery { files, inputs, .. }
            | Edit::RefreshQueries { files, inputs }
            | Edit::ModelReport { files, inputs, .. }
            | Edit::RefreshReports { files, inputs }
            | Edit::LoadDax { files, inputs, .. } = edit
            {
                // Запрос видит файл под тем именем, которым его назвали.
                for name in files.iter() {
                    call.cancel.check()?;
                    let load = || -> Result<_, Failure> {
                        let path = self.settings.access.readable(name)?;
                        Ok(read(&path, self.settings.limits.max_file_bytes)?)
                    };
                    let bytes = load().map_err(|failure: Failure| failure.in_edit(index))?;
                    revisions.push(Fingerprint::of(&bytes));
                    inputs.push(QueryInput {
                        path: name.clone(),
                        bytes: bytes.into(),
                    });
                }
                continue;
            }
            if let Edit::EditBand { edits, .. } = edit {
                let inner = self.load_inputs(edits, scope, call);
                let inner = inner.map_err(|failure| failure.in_edit(index))?;
                *edits = inner.edits;
                revisions.extend(inner.revisions);
                continue;
            }
            let path = match edit {
                Edit::ReplacePicture { image, .. }
                | Edit::InsertPicture { image, .. }
                | Edit::AddImage { image, .. } => image.clone(),
                Edit::SetAnnotation {
                    image: Some(image), ..
                }
                | Edit::SetContent {
                    image: Some(image), ..
                } => image.clone(),
                Edit::AddMedia { media, .. } => media.clone(),
                _ => continue,
            };
            call.cancel.check()?;
            let mut load = || -> Result<_, Failure> {
                let path = self.settings.access.readable(&path)?;
                let bytes = read(&path, self.settings.limits.max_file_bytes)?;
                let revision = Fingerprint::of(&bytes);
                match edit {
                    Edit::ReplacePicture { picture, .. }
                    | Edit::InsertPicture { picture, .. }
                    | Edit::AddImage { picture, .. }
                    | Edit::SetAnnotation { picture, .. }
                    | Edit::SetContent { picture, .. } => *picture = Some(read_picture(bytes)?),
                    Edit::AddMedia { recording, .. } => *recording = Some(read_recording(bytes)?),
                    _ => {}
                }
                Ok(revision)
            };
            revisions.push(load().map_err(|failure| failure.in_edit(index))?);
        }
        Ok(Loaded { edits, revisions })
    }
}
