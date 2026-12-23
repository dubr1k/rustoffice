//! Одна работа для всех документов папки: перечень, правка или экспорт.

use std::fs;
use std::path::{Path, PathBuf};

use ro_commands::ErrorCode;
use ro_documents::{DocumentKind, Foreign, OpenDocument};
use ro_export::Format;
use ro_i18n::tr;

use super::{Call, Engine, Event, Scope};
use crate::Failure;
use crate::contract::{
    ChangeRequest, ErrorReport, ExportRequest, FolderItem, FolderRequest, FolderResult, ItemStatus,
};

/// Больше файлов за один вызов не обрабатывается: ответ и время разрослись бы.
const MAX_FILES: usize = 500;
const MAX_DEPTH: usize = 16;

/// Что делать с каждым файлом.
enum Work<'a> {
    List,
    Edit(&'a Path),
    Export(&'a Path, Format),
}

impl Engine {
    pub(super) fn folder(
        &self,
        request: &FolderRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<FolderResult, Failure> {
        let folder = self.settings.access.readable(&request.path)?;
        if !folder.is_dir() {
            return Err(Failure::invalid(
                "path должен быть папкой",
                "path must be a folder",
            ));
        }
        let output = request.output.as_deref();
        let output = output.map(|path| self.target_folder(path)).transpose()?;
        let work = work(request, output.as_deref())?;
        let mut files = Vec::new();
        let mask = request.r#match.as_deref().unwrap_or("*");
        let is_deep = request.recursive.unwrap_or(false);
        collect(
            &folder,
            mask,
            if is_deep { MAX_DEPTH } else { 0 },
            &mut files,
        );
        // Готовые копии внутри той же папки исходниками не считаются.
        if let Some(output) = output.as_ref().filter(|own| **own != folder) {
            files.retain(|path| !path.starts_with(output));
        }
        files.sort();
        let is_truncated = files.len() > MAX_FILES;
        files.truncate(MAX_FILES);
        if is_truncated && !matches!(work, Work::List) {
            return Err(Failure::with(ErrorCode::InvalidRequest, |language| {
                tr!(
                    language,
                    "в папке больше {MAX_FILES} документов, сузьте match",
                    "the folder has more than {MAX_FILES} documents, narrow match"
                )
            }));
        }
        let total = files.len();
        let mut items = Vec::with_capacity(total);
        for (done, path) in files.iter().enumerate() {
            let inner = path.strip_prefix(&folder).unwrap_or(path);
            let name = inner.to_string_lossy();
            (call.report)(Event::Step {
                done,
                total,
                name: &name,
            });
            // После отмены оставшиеся файлы получают статус, а не исчезают.
            let outcome = call.cancel.check().map_err(Failure::from);
            let outcome =
                outcome.and_then(|()| self.one_of_folder(request, &work, path, inner, scope, call));
            items.push(match outcome {
                Ok(item) => item,
                Err(failure) => FolderItem {
                    status: match failure.code {
                        ErrorCode::Cancelled => ItemStatus::Cancelled,
                        _ => ItemStatus::Failed,
                    },
                    error: Some(ErrorReport::new(&failure, scope.language)),
                    ..FolderItem::new(path)
                },
            });
        }
        Ok(FolderResult {
            path: folder.to_string_lossy().into_owned(),
            ok: items.iter().all(|item| item.status == ItemStatus::Done),
            files: items,
            truncated: is_truncated,
        })
    }

    /// Папка для копий. Её ещё может не быть.
    fn target_folder(&self, path: &str) -> Result<PathBuf, Failure> {
        let inner = Path::new(path).join("file");
        let mut target = self.settings.access.writable(&inner.to_string_lossy())?;
        target.pop();
        Ok(target)
    }

    fn one_of_folder(
        &self,
        request: &FolderRequest,
        work: &Work<'_>,
        path: &Path,
        inner: &Path,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<FolderItem, Failure> {
        let source = path.to_string_lossy().into_owned();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let mut item = FolderItem::new(path);
        match work {
            Work::List => {
                let known = fs::metadata(path).ok();
                item.size = known.map(|known| known.len());
            }
            Work::Export(output, format) => {
                let own = ExportRequest {
                    path: source,
                    output: text(output.join(inner.with_extension(format.extension()))),
                    format: Some(format.id().to_owned()),
                    language: request.language.clone(),
                    ..ExportRequest::default()
                };
                let done = self.export(&own, scope, call)?;
                item.outputs = done.files.into_iter().map(|file| file.path).collect();
                item.warnings = done.warnings;
            }
            Work::Edit(output) => {
                let view = self.view(&source, scope)?;
                let extension = saved_extension(path, &view.document);
                let key = request.key.as_ref();
                let own = ChangeRequest {
                    path: Some(source),
                    revision: Some(view.revision.to_string()),
                    edits: request.edits.clone().unwrap_or_default(),
                    output: Some(text(output.join(inner.with_extension(extension)))),
                    // У каждого файла свой ключ: повтор пропустит готовые копии.
                    key: key.map(|key| format!("{key}\n{}", inner.to_string_lossy())),
                    expect: request.expect.clone(),
                    language: request.language.clone(),
                    ..ChangeRequest::default()
                };
                let done = self.apply(&own, scope, call)?;
                item.changes = Some(done.changes.len());
                item.outputs = vec![done.path];
                item.warnings = done.warnings;
            }
        }
        Ok(item)
    }
}

fn work<'a>(request: &FolderRequest, output: Option<&'a Path>) -> Result<Work<'a>, Failure> {
    let format = request.format.as_deref();
    let format = format.map(|name| {
        Format::from_id(name)
            .ok_or_else(|| Failure::invalid("неизвестный формат экспорта", "unknown export format"))
    });
    match (&request.edits, format.transpose()?, output) {
        (None, None, None) => Ok(Work::List),
        (Some(_), None, Some(output)) => Ok(Work::Edit(output)),
        (None, Some(format), Some(output)) => Ok(Work::Export(output, format)),
        (Some(_), Some(_), _) => Err(Failure::invalid(
            "нужно одно из двух: edits или format",
            "give either edits or format, not both",
        )),
        (_, _, None) => Err(Failure::invalid(
            "укажите output: папку для новых файлов",
            "specify output: the folder for the new files",
        )),
        (None, None, Some(_)) => Err(Failure::invalid(
            "укажите, что сделать: edits или format",
            "specify what to do: edits or format",
        )),
    }
}

/// Чужой формат сохраняется как документ Office, свой — под тем же именем.
fn saved_extension(path: &Path, document: &OpenDocument) -> String {
    let own = path.extension().unwrap_or_default().to_string_lossy();
    match Foreign::of_extension(&own) {
        Some(_) => document.plain_extension().to_owned(),
        None => own.into_owned(),
    }
}

fn is_document(path: &Path) -> bool {
    let own = path.extension().unwrap_or_default().to_string_lossy();
    let is_own = |kind: DocumentKind| {
        let mut known = kind.extensions().iter();
        known.any(|known| known.eq_ignore_ascii_case(&own))
    };
    Foreign::of_extension(&own).is_some() || DocumentKind::ALL.into_iter().any(is_own)
}

/// Документы папки. Ссылки не раскрываются: за ними может быть чужая папка
/// или круг. Недоступная вложенная папка пропускается.
fn collect(folder: &Path, mask: &str, depth: usize, output: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        // Перечень сверх предела только сообщает о том, что файлов больше.
        if output.len() > MAX_FILES * 4 {
            return;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Скрытые файлы и метки открытых документов Office.
        if name.starts_with('.') || name.starts_with("~$") {
            continue;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth > 0 => collect(&path, mask, depth - 1, output),
            Ok(kind) if kind.is_file() && is_document(&path) => {
                let mut masks = mask.split(',').map(str::trim);
                if masks.any(|mask| fits(mask, &name)) {
                    output.push(path);
                }
            }
            _ => {}
        }
    }
}

/// Подходит ли имя к маске, где `*` — любые знаки, а `?` — один.
fn fits(mask: &str, name: &str) -> bool {
    let letters = |text: &str| -> Vec<char> { text.to_lowercase().chars().collect() };
    let (mask, name) = (letters(mask), letters(name));
    let (mut at, mut place) = (0, 0);
    // Последняя звезда и место, до которого она уже растянута.
    let mut star: Option<(usize, usize)> = None;
    while place < name.len() {
        match (mask.get(at), star) {
            (Some('*'), _) => {
                star = Some((at, place));
                at += 1;
            }
            (Some(letter), _) if *letter == '?' || *letter == name[place] => {
                at += 1;
                place += 1;
            }
            (_, Some((known, reached))) => {
                star = Some((known, reached + 1));
                at = known + 1;
                place = reached + 1;
            }
            _ => return false,
        }
    }
    mask[at..].iter().all(|letter| *letter == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_choose_names() {
        for (mask, name) in [
            ("*", "Отчёт.docx"),
            ("*.DOCX", "Отчёт.docx"),
            ("отчёт*.xlsx", "Отчёт за март.xlsx"),
            ("а?.md", "аб.md"),
            ("*март*", "Отчёт за март.xlsx"),
        ] {
            assert!(fits(mask, name), "{mask} {name}");
        }
        for (mask, name) in [("*.docx", "a.xlsx"), ("а?.md", "а.md"), ("", "a.md")] {
            assert!(!fits(mask, name), "{mask} {name}");
        }
    }
}
