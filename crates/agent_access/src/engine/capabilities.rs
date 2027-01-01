//! Сведения о сборке.

use std::path::PathBuf;

use ro_calc::{catalog, is_implemented};
use ro_commands::{ErrorCode, SCHEMA_VERSION, operation_example, operation_schema, operations_for};
use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase, tr};
use ro_ocr::Engine as Tesseract;
use serde_json::Map;

use super::change::parse_kind;
use super::{Engine, Scope};
use crate::Failure;
use crate::contract::{
    CapabilitiesRequest, CapabilitiesResult, Features, FormatInfo, FunctionInfo, OcrInfo,
    OperationSummary, TemplateInfo, Tool,
};

impl Engine {
    pub(super) fn capabilities(
        &self,
        request: &CapabilitiesRequest,
        scope: Scope,
    ) -> Result<CapabilitiesResult, Failure> {
        let language = scope.language;
        let only = request.kind.as_deref().map(parse_kind).transpose()?;
        let kinds = DocumentKind::ALL.into_iter();
        let formats = kinds
            .filter(|kind| only.is_none_or(|only| only == *kind))
            .map(|kind| format_info(kind, only.is_some(), language))
            .collect();
        let functions = request.functions.as_ref().map(|names| {
            let names = names.iter();
            names
                .map(|name| function_info(name, language))
                .collect::<Result<Vec<_>, _>>()
        });
        let schemas = request.schemas.as_ref().map(|names| {
            let names = names.iter().map(|name| {
                let tool = Tool::find(name).ok_or_else(|| {
                    Failure::invalid("такой команды нет", "there is no such command")
                })?;
                Ok((name.clone(), tool.schemas(language)))
            });
            names.collect::<Result<Map<_, _>, Failure>>()
        });
        let text = |folders: &[PathBuf]| {
            let folders = folders.iter();
            folders
                .map(|folder| folder.to_string_lossy().into_owned())
                .collect()
        };
        let folders = self.settings.access.folders();
        let entries = catalog::entries();
        let computed = entries.iter().filter(|entry| is_implemented(entry.name));
        Ok(CapabilitiesResult {
            product: "RustOffice by dubr1k".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            schema: SCHEMA_VERSION.into(),
            formats,
            features: Features {
                ocr: ocr_info(),
                formula_functions: computed.count(),
                catalog_functions: entries.len(),
                max_file_bytes: self.settings.limits.max_file_bytes,
                macros: false,
                network: false,
            },
            read_folders: folders.map(|(read, _)| text(read)),
            write_folders: folders.map(|(_, write)| text(write)),
            functions: functions.transpose()?,
            schemas: schemas.transpose()?,
        })
    }
}

fn format_info(kind: DocumentKind, is_detailed: bool, language: Language) -> FormatInfo {
    let address = match kind {
        DocumentKind::Writer => Phrase::new(
            "абзац p5 или абзацы p5:p9",
            "paragraph p5 or paragraphs p5:p9",
        ),
        DocumentKind::Sheets => Phrase::new(
            "Лист!A1:C3, имя листа или имя диапазона",
            "Sheet!A1:C3, a sheet name or a defined name",
        ),
        DocumentKind::Slides => Phrase::new(
            "слайд s256 или #2 по порядку, фигура s256/o3, заголовок s256/title",
            "slide s256 or #2 by position, shape s256/o3, title s256/title",
        ),
        DocumentKind::Markdown => Phrase::new(
            "строки 10:20, заголовок h2, задача t1",
            "lines 10:20, heading h2, task t1",
        ),
        DocumentKind::Latex => Phrase::new("строки 10:20, раздел h2", "lines 10:20, section h2"),
        DocumentKind::Pdf => Phrase::new(
            "страницы 1:3, строка страницы 2/5, распознанное слово 2/w1, пометка a1",
            "pages 1:3, line of a page 2/5, recognized word 2/w1, annotation a1",
        ),
    };
    let operations = operations_for(kind).map(|info| OperationSummary {
        op: info.name.into(),
        about: info.about.get(language).into(),
        schema: is_detailed.then(|| operation_schema(info, language)),
        example: is_detailed.then(|| operation_example(info, kind, language)),
    });
    let templates = ro_templates::all().iter();
    let templates = templates
        .filter(|template| template.kind == kind)
        .map(|template| TemplateInfo {
            name: template.id.into(),
            about: template.about.get(language).into(),
        });
    FormatInfo {
        same_format_copies: match kind {
            DocumentKind::Writer => &["doc", "odt", "pages"][..],
            DocumentKind::Sheets => &["xls", "ods", "numbers"],
            DocumentKind::Slides => &["ppt", "odp", "key"],
            _ => &[],
        }
        .iter()
        .map(|name| (*name).to_owned())
        .collect(),
        templates: templates.collect(),
        kind: kind.id().into(),
        extension: kind.extension().into(),
        address: address.get(language).into(),
        create: kind != DocumentKind::Pdf,
        exports: ro_export::Format::of(kind)
            .iter()
            .map(|format| format.id().to_owned())
            .collect(),
        operations: operations.collect(),
    }
}

/// Функция по английскому или русскому имени.
fn function_info(name: &str, language: Language) -> Result<FunctionInfo, Failure> {
    let upper = name.trim().to_uppercase();
    let entry = catalog::find(&upper).or_else(|| catalog::by_russian_name(&upper));
    let entry = entry.ok_or_else(|| {
        Failure::with(ErrorCode::NotFound, |language| {
            tr!(
                language,
                "функции {name} нет в реестре Excel",
                "there is no function {name} in the Excel catalog"
            )
        })
    })?;
    let is_supported = is_implemented(entry.name);
    let reason = catalog::gap(entry.name).map(|reason| reason.get(language).to_owned());
    Ok(FunctionInfo {
        name: entry.name.into(),
        russian: entry.russian.into(),
        category: entry.category.into(),
        syntax: entry.syntax.into(),
        since: entry.since.into(),
        supported: is_supported,
        reason: reason.filter(|_| !is_supported),
    })
}

fn ocr_info() -> OcrInfo {
    // Файл может существовать, а запуск из текущего окружения быть запрещён.
    if let Ok(engine) = Tesseract::find()
        && let Ok(version) = engine.version()
        && !version.is_empty()
    {
        let languages = engine.languages().unwrap_or_default();
        return OcrInfo {
            // osd определяет ориентацию и письменность, но не распознаёт текст.
            available: languages.iter().any(|name| name != "osd"),
            version: Some(version),
            languages,
        };
    }
    OcrInfo {
        available: false,
        version: None,
        languages: Vec::new(),
    }
}
