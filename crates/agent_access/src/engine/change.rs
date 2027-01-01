//! Предпросмотр и запись новой копии.

use std::path::Path;

use ro_commands::{
    Change, Edit, ErrorCode, SCHEMA_VERSION, address_in_copy, leftovers, plan, warnings,
};
use ro_documents::{DocumentKind, Foreign, OpenDocument};
use ro_i18n::{Phrase, tr};
use ro_storage::{Fingerprint, StorageError, read, write_copy, write_new};

use super::checks::{check, require};
use super::recognition::recognize;
use super::source::expect_revision;
use super::{Call, Engine, Scope};
use crate::Failure;
use crate::contract::{ApplyResult, ChangeRequest, Checked, PreviewResult};
use crate::ledger::Known;

pub(super) const LABEL: Phrase = Phrase::new("Правка агента", "Agent edit");
const ORIGIN_DROPPED: Phrase = Phrase::new(
    "Исходник отмечен Windows как файл из интернета, но папка копии такую отметку не хранит. Office откроет копию без защищённого просмотра",
    "Windows marks the source as downloaded from the internet, but the folder of the copy cannot keep this mark. Office will open the copy without Protected View",
);
/// Сколько изменений и какой длины попадает в ответ.
const MAX_CHANGES: usize = 50;
const MAX_TEXT: usize = 200;

/// Проверенная копия в памяти.
struct Prepared {
    source: Option<(String, Fingerprint)>,
    bytes: Vec<u8>,
    changes: Vec<Change>,
    consequences: Vec<Change>,
    is_truncated: bool,
    warnings: Vec<String>,
    checked: Vec<Checked>,
}

impl Engine {
    pub(super) fn preview(
        &self,
        request: &ChangeRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<PreviewResult, Failure> {
        let tab = request.path.as_deref().map(|path| self.tab(path));
        if let Some(tab) = tab.transpose()?.flatten() {
            return self.preview_tab(tab, request, scope, call);
        }
        if let Some(output) = &request.output {
            self.settings.access.writable(output)?;
        }
        let edits = self.load_inputs(&request.edits, scope, call)?.edits;
        let prepared = self.prepare(request, edits, scope, call)?;
        let (path, revision) = prepared.source.unzip();
        Ok(PreviewResult {
            path,
            revision: revision.map(|revision| revision.to_string()),
            changes: prepared.changes,
            consequences: prepared.consequences,
            changes_truncated: prepared.is_truncated,
            warnings: prepared.warnings,
            checked: prepared.checked,
        })
    }

    pub(super) fn apply(
        &self,
        request: &ChangeRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<ApplyResult, Failure> {
        let output = request.output.as_deref().ok_or_else(|| {
            Failure::invalid(
                "укажите output: путь новой копии",
                "specify output: the path of the new copy",
            )
        })?;
        let target = self.settings.access.writable(output)?;
        let loaded = self.load_inputs(&request.edits, scope, call)?;
        let change = change_fingerprint(request, &loaded.revisions, &target);
        if let Some(done) = self.repeated(request, &change, &target, scope)? {
            return Ok(done);
        }
        if std::fs::symlink_metadata(&target).is_ok() {
            return Err(StorageError::Exists(target).into());
        }
        let prepared = self.prepare(request, loaded.edits, scope, call)?;
        require(&prepared.checked)?;
        let revision = Fingerprint::of(&prepared.bytes);
        if let (Some(ledger), Some(key)) = (&self.ledger, &request.key) {
            let scope = self.settings.access.scope();
            ledger.record(&scope, key, &change, &revision)?;
        }
        self.settings.access.create_folder(&target)?;
        // Последняя возможность остановиться: дальше копия уже видна.
        call.cancel.check()?;
        let stored = match &prepared.source {
            Some((source, _)) => write_copy(&target, &prepared.bytes, Path::new(source))?,
            None => write_new(&target, &prepared.bytes)?,
        };
        let mut warnings = prepared.warnings;
        if stored.origin_mark_dropped {
            warnings.push(ORIGIN_DROPPED.get(scope.language).to_owned());
        }
        Ok(ApplyResult {
            path: stored.path.to_string_lossy().into_owned(),
            revision: stored.revision.to_string(),
            size: stored.size,
            repeated: false,
            changes: prepared.changes,
            consequences: prepared.consequences,
            changes_truncated: prepared.is_truncated,
            warnings,
            checked: prepared.checked,
        })
    }

    /// Ответ на повтор уже выполненного запроса.
    fn repeated(
        &self,
        request: &ChangeRequest,
        change: &Fingerprint,
        target: &Path,
        scope: Scope,
    ) -> Result<Option<ApplyResult>, Failure> {
        let (Some(ledger), Some(key)) = (&self.ledger, &request.key) else {
            return Ok(None);
        };
        let found = match read(target, self.settings.limits.max_file_bytes) {
            Ok(bytes) => Some(bytes),
            Err(StorageError::NotFound(_)) => None,
            Err(error) => return Err(error.into()),
        };
        let revision = found.as_deref().map(Fingerprint::of);
        let access = self.settings.access.scope();
        let known = ledger.check(&access, key, change, revision.as_ref())?;
        let (Known::Done, Some(bytes), Some(revision)) = (known, found, revision) else {
            return Ok(None);
        };
        let size = bytes.len() as u64;
        let extension = target.extension().unwrap_or_default().to_string_lossy();
        let copy = self.reopen(bytes, &extension, scope)?;
        let checked = check(&copy, request.expect.as_deref(), scope)?;
        require(&checked)?;
        Ok(Some(ApplyResult {
            path: target.to_string_lossy().into_owned(),
            revision: revision.to_string(),
            size,
            repeated: true,
            changes: Vec::new(),
            consequences: Vec::new(),
            changes_truncated: false,
            warnings: warnings(&copy, scope.language),
            checked,
        }))
    }

    fn reopen(
        &self,
        bytes: impl Into<std::sync::Arc<[u8]>>,
        extension: &str,
        scope: Scope,
    ) -> Result<OpenDocument, Failure> {
        let options = self.options(scope);
        // OpenDocument определяем по пакету. Исходный код и заметки нельзя
        // повторно распознавать как RTF или таблицу по первым строкам.
        match Foreign::of_extension(extension) {
            Some(Foreign::Odt | Foreign::Ods | Foreign::Odp) => {
                Ok(OpenDocument::open_named(bytes, extension, &options)?)
            }
            _ => Ok(OpenDocument::open_own(bytes, extension, &options)?),
        }
    }

    /// Выполняет правку в памяти: сверяет ревизию, применяет операции,
    /// собирает файл и открывает его заново.
    fn prepare(
        &self,
        request: &ChangeRequest,
        mut edits: Vec<Edit>,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<Prepared, Failure> {
        check_schema(request.schema.as_deref())?;
        let (mut document, bytes, source) = match (&request.path, &request.new) {
            (Some(path), None) => {
                if request.revision.is_none() {
                    return Err(Failure::invalid(
                        "укажите revision из inspect",
                        "specify the revision returned by inspect",
                    ));
                }
                let source = self.open(path, scope)?;
                expect_revision(request.revision.as_deref(), &source.revision, || {
                    addresses(&request.edits)
                })?;
                let path = source.path.to_string_lossy().into_owned();
                (source.document, source.bytes, Some((path, source.revision)))
            }
            (None, Some(name)) => {
                let options = self.options(scope);
                let document = match ro_templates::find(name) {
                    Some(template) => template.build(&options).map_err(|reason| {
                        Failure::with(ErrorCode::Unsupported, |language| {
                            tr!(
                                language,
                                "документ по шаблону не создан: {reason}",
                                "the document was not created from the template: {reason}"
                            )
                        })
                    })?,
                    None => OpenDocument::blank(parse_new(name)?, &options)?,
                };
                (document, Vec::new().into(), None)
            }
            _ => {
                return Err(Failure::invalid(
                    "нужен либо path, либо new",
                    "either path or new is needed",
                ));
            }
        };
        call.cancel.check()?;
        require(&check(&document, request.before.as_deref(), scope)?)?;
        let name = request.output.as_deref().or(request.path.as_deref());
        let name = name.and_then(|name| Path::new(name).file_name());
        ro_export::surround(
            &mut document,
            &name.unwrap_or_default().to_string_lossy(),
            scope.language,
            ro_host::utc_offset_minutes(),
        );
        recognize(&document, &bytes, &mut edits, call, scope.language)?;
        let is_signed = document.traits().is_signed;
        let planned = plan(&document, &edits, LABEL, scope.language)?;
        let (mut changes, mut consequences) =
            (planned.changes.clone(), planned.consequences.clone());
        planned.apply(&mut document)?;
        call.cancel.check()?;
        // Имя с расширением шаблона или документа меняет и тип файла.
        let output = request.output.as_deref().map(Path::new);
        let extension = output.and_then(Path::extension).unwrap_or_default();
        let extension = extension.to_string_lossy();
        let same = super::same_format::output(&document, &extension);
        let (written, kept) = match same {
            Some(format) => super::same_format::copy(&document, format, scope, call)?,
            None => write(&document, &extension)?,
        };
        call.cancel.check()?;
        let copy = self.reopen(written.clone(), &extension, scope)?;
        for change in &mut changes {
            change.copy_at = address_in_copy(&document, &copy, &change.at);
        }
        if same.is_some() {
            super::same_format::verify(&document, &copy, &changes, scope)?;
        }
        let is_truncated = shorten(&mut changes) | shorten(&mut consequences);
        let mut warnings = warnings(&copy, scope.language);
        warnings.extend(leftovers(&document, scope.language));
        warnings.extend(kept.iter().map(|own| own.get(scope.language).to_owned()));
        if is_signed {
            let text = scope.language.pick(
                "Подпись исходника к копии не относится",
                "The signature of the source does not cover the copy",
            );
            warnings.insert(0, text.to_owned());
        }
        Ok(Prepared {
            source,
            bytes: written,
            changes,
            consequences,
            is_truncated,
            warnings,
            checked: check(&copy, request.expect.as_deref(), scope)?,
        })
    }
}

/// Основной формат редактора или правка исходного пакета iWork.
/// Копии с обратным преобразованием готовит same_format.
fn write(document: &OpenDocument, extension: &str) -> Result<(Vec<u8>, Vec<Phrase>), Failure> {
    let Some(format) = Foreign::of_extension(extension) else {
        return Ok((document.write_as(extension)?, Vec::new()));
    };
    // Шаблон отличается не только расширением.
    let is_main = format.extensions().first() == Some(&&*extension.to_ascii_lowercase());
    if is_main && document.returns_to() == Some(format) {
        return Ok(document.write_back()?);
    }
    let own = format.kind().extension();
    Err(Failure::with(ErrorCode::InvalidRequest, |language| {
        tr!(
            language,
            "правка записывается в .{own}. Файл .{extension} создаёт export",
            "an edit is written as .{own}. Use export to create a .{extension} file"
        )
    }))
}

pub(super) fn parse_kind(text: &str) -> Result<DocumentKind, Failure> {
    DocumentKind::from_id(text).ok_or_else(|| {
        Failure::with(ErrorCode::InvalidRequest, |language| {
            let known = DocumentKind::ALL.map(DocumentKind::id).join(", ");
            tr!(
                language,
                "неизвестный вид документа: {text}. Допустимы {known}",
                "unknown document kind: {text}. Use one of {known}"
            )
        })
    })
}

/// Вид пустого документа. Имена шаблонов проверены раньше.
fn parse_new(text: &str) -> Result<DocumentKind, Failure> {
    DocumentKind::from_id(text).ok_or_else(|| {
        Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "в new нужен вид документа или имя шаблона из capabilities, а не {text}",
                "new takes a document kind or a template name from capabilities, not {text}"
            )
        })
    })
}

/// Добавочные поля не меняют основную версию, поэтому сверяется только она.
pub(super) fn check_schema(wanted: Option<&str>) -> Result<(), Failure> {
    let major = |version: &str| version.split('.').next().map(str::to_owned);
    match wanted {
        Some(wanted) if major(wanted) != major(SCHEMA_VERSION) => {
            Err(Failure::with(ErrorCode::Unsupported, |language| {
                tr!(
                    language,
                    "версия контракта {wanted} не поддерживается, нужна {SCHEMA_VERSION}",
                    "contract version {wanted} is not supported, use {SCHEMA_VERSION}"
                )
            }))
        }
        _ => Ok(()),
    }
}

/// Отпечаток правки. Одинаковый ключ с другой правкой — ошибка.
fn change_fingerprint(
    request: &ChangeRequest,
    pictures: &[Fingerprint],
    target: &Path,
) -> Fingerprint {
    let edits = serde_json::to_vec(&request.edits).unwrap_or_default();
    let text = |value: &Option<String>| value.clone().unwrap_or_default().into_bytes();
    let (path, new) = (text(&request.path), text(&request.new));
    let revision = text(&request.revision);
    let target = target.to_string_lossy();
    let mut parts = vec![
        SCHEMA_VERSION.as_bytes(),
        &path,
        &new,
        &revision,
        &edits,
        target.as_bytes(),
    ];
    let pictures: Vec<String> = pictures.iter().map(Fingerprint::to_string).collect();
    parts.extend(pictures.iter().map(String::as_bytes));
    Fingerprint::of_parts(&parts)
}

pub(super) fn addresses(edits: &[Edit]) -> Vec<String> {
    let mut output: Vec<String> = Vec::new();
    for edit in edits {
        let value = serde_json::to_value(edit).unwrap_or_default();
        let named = ["at", "from", "to"]
            .iter()
            .filter_map(|name| value.get(name));
        for at in named.filter_map(|at| at.as_str()) {
            if !output.iter().any(|known| known == at) {
                output.push(at.to_owned());
            }
        }
    }
    output
}

/// Сокращает перечень изменений. Полный текст читается по адресу.
pub(super) fn shorten(changes: &mut Vec<Change>) -> bool {
    let mut is_shortened = changes.len() > MAX_CHANGES;
    changes.truncate(MAX_CHANGES);
    for change in changes {
        for text in [&mut change.before, &mut change.after] {
            if let Some((end, _)) = text.char_indices().nth(MAX_TEXT) {
                text.truncate(end);
                text.push('…');
                is_shortened = true;
            }
        }
    }
    is_shortened
}
