//! Экспорт в другой формат. Документ не меняется, готовые файлы новые.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ro_commands::{ErrorCode, warnings};
use ro_export::{DEFAULT_DPI, ExportError, Format, Layout, Order, ReadPicture, ReviewView, export};
use ro_i18n::{Phrase, tr};
use ro_storage::{Fingerprint, StorageError, locate_beside, read, write_copy};

use super::source::expect_revision;
use super::{Call, Engine, Event, Scope};
use crate::contract::{ExportRequest, ExportResult, ExportedFile};
use crate::{Access, Failure};

/// Файл рисунка больше этого рядом с документом не читается.
const MAX_PICTURE: u64 = 64 << 20;
pub(super) const LOSSES: Phrase = Phrase::new(
    "Часть нарисованного передана неточно. Просмотрите файл",
    "Some of the drawing was not carried over exactly. Look through the file",
);

impl Engine {
    pub(super) fn export(
        &self,
        request: &ExportRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<ExportResult, Failure> {
        let target = self.settings.access.writable(&request.output)?;
        let order = order(request, &target, scope)?;
        let source = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &source.revision, Vec::new)?;
        let warnings = warnings(&source.document, scope.language);
        let name = tr!(scope.language, "страница", "page");
        let progress = |done: usize, total: usize| {
            (call.report)(Event::Step {
                done,
                total,
                name: &name,
            });
        };
        let own = self.material(&source, Some(&source.path));
        let outcome = export(own, &order, call.cancel, &progress)?;
        let targets = ro_export::paths(&target, &outcome.files);
        let bytes: Vec<&[u8]> = outcome.files.iter().map(|file| &*file.bytes).collect();
        let is_repeated = self.is_written(&targets, &bytes)?;
        if !is_repeated {
            self.settings.access.create_folder(&target)?;
            // Последняя возможность остановиться: дальше файлы уже видны.
            call.cancel.check()?;
            write_all(&targets, &bytes, &source.path)?;
        }
        let files = targets.iter().zip(&outcome.files).map(|(path, file)| {
            let revision = Fingerprint::of(&file.bytes).to_string();
            ExportedFile {
                path: path.to_string_lossy().into_owned(),
                page: file.page,
                revision,
                size: file.bytes.len() as u64,
            }
        });
        let losses = outcome.has_losses.then(|| LOSSES.get(scope.language));
        Ok(ExportResult {
            source: source.path.to_string_lossy().into_owned(),
            source_revision: source.revision.to_string(),
            format: order.format.id().to_owned(),
            files: files.collect(),
            repeated: is_repeated,
            warnings: losses
                .into_iter()
                .chain(outcome.notes.iter().map(|note| note.get(scope.language)))
                .map(str::to_owned)
                .chain(super::papers::remarks(outcome.remarks, scope))
                .chain(warnings)
                .collect(),
        })
    }

    /// Записаны ли уже такие же файлы. Чужой файл на их месте — отказ, пока
    /// ничего не создано.
    pub(super) fn is_written(&self, targets: &[PathBuf], files: &[&[u8]]) -> Result<bool, Failure> {
        let mut same = 0;
        for (path, bytes) in targets.iter().zip(files) {
            match read(path, self.settings.limits.max_file_bytes) {
                Ok(known) if known == *bytes => same += 1,
                Err(StorageError::NotFound(_)) => {}
                _ => return Err(StorageError::Exists(path.clone()).into()),
            }
        }
        match targets.get(same) {
            None => Ok(true),
            // Прежняя попытка записала не всё: её файлы остаются на месте.
            Some(_) if same > 0 => Err(StorageError::Exists(targets[0].clone()).into()),
            Some(_) => Ok(false),
        }
    }
}

/// Записывает все файлы или ни одного.
pub(super) fn write_all(
    targets: &[PathBuf],
    files: &[&[u8]],
    source: &Path,
) -> Result<(), Failure> {
    for (index, (path, bytes)) in targets.iter().zip(files).enumerate() {
        if let Err(error) = write_copy(path, bytes, source) {
            for own in &targets[..index] {
                let _ = std::fs::remove_file(own);
            }
            return Err(error.into());
        }
    }
    Ok(())
}

fn order(request: &ExportRequest, target: &Path, scope: Scope) -> Result<Order, Failure> {
    let format = match &request.format {
        Some(name) => Format::from_id(name),
        None => Format::of_path(target),
    };
    let format = format.ok_or_else(|| {
        let known = Format::ALL.map(Format::id).join(", ");
        Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "неизвестный формат экспорта. Допустимы {known}",
                "unknown export format. Use one of {known}"
            )
        })
    })?;
    // Файл с чужим расширением система открыла бы не той программой.
    if !format.fits(target) {
        let id = format.extension();
        return Err(Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "имя в output должно оканчиваться на .{id}",
                "the name in output must end with .{id}"
            )
        }));
    }
    let review = review(request.changes.as_deref())?;
    let layout = match &request.layout {
        Some(name) => Layout::from_id(name).ok_or_else(|| {
            let known = Layout::ALL.map(Layout::id).join(", ");
            Failure::with(ErrorCode::InvalidRequest, |language| {
                tr!(language, "поле layout: {known}", "field layout: {known}")
            })
        })?,
        None => Layout::default(),
    };
    let pages = request.pages.as_deref().map(str::parse).transpose()?;
    Ok(Order {
        process: request.process.as_deref().map(str::parse).transpose()?,
        pages,
        layout,
        dpi: request.dpi.unwrap_or(DEFAULT_DPI),
        review,
        ..Order::new(format, scope.language)
    })
}

/// Как показывать исправления.
pub(super) fn review(name: Option<&str>) -> Result<ReviewView, Failure> {
    match name {
        None | Some("final") => Ok(ReviewView::Final),
        Some("original") => Ok(ReviewView::Original),
        Some("markup") => Ok(ReviewView::Markup),
        Some(_) => Err(Failure::invalid(
            "поле changes: final, original или markup",
            "field changes: final, original or markup",
        )),
    }
}

/// Рисунки рядом с документом читаются только из разрешённых папок.
pub(super) fn pictures(access: Access) -> ReadPicture {
    Arc::new(move |document, address| {
        let path = locate_beside(document, address, &[]).ok()?;
        let path = access.readable(&path.to_string_lossy()).ok()?;
        read(&path, MAX_PICTURE).ok()
    })
}

impl From<ExportError> for Failure {
    fn from(error: ExportError) -> Self {
        let code = match &error {
            ExportError::Document(error) => return error.clone().into(),
            ExportError::Cancelled => ErrorCode::Cancelled,
            ExportError::Unsupported(..) | ExportError::NoOriginal(_) | ExportError::PdfText(_) => {
                ErrorCode::Unsupported
            }
            ExportError::Empty
            | ExportError::Processing(_)
            | ExportError::Pages(_)
            | ExportError::NoPages(_)
            | ExportError::Layout(_)
            | ExportError::UnknownPage(..)
            | ExportError::TooManyPages(_)
            | ExportError::Density => ErrorCode::InvalidRequest,
            ExportError::Edit(_)
            | ExportError::Writer(_)
            | ExportError::Sheets(_)
            | ExportError::Slides(_) => ErrorCode::Unsupported,
            ExportError::Pdf(_)
            | ExportError::Table(_)
            | ExportError::Rtf(_)
            | ExportError::OpenDocument(_)
            | ExportError::Page(_)
            | ExportError::Package(_)
            | ExportError::Workbook(_)
            | ExportError::Binary(_)
            | ExportError::Xls(_)
            | ExportError::Doc(_)
            | ExportError::Ppt(_)
            | ExportError::Presentation(_) => ErrorCode::VerificationFailed,
            ExportError::Papers(_)
            | ExportError::Press(_)
            | ExportError::Render(_)
            | ExportError::Picture => ErrorCode::Io,
        };
        Self::new(code, &error)
    }
}
