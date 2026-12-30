use ro_commands::{Change, Difference, Item};
use ro_i18n::{Language, Localize};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::described::{Described, record};
use crate::Failure;

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct OperationSummary {
        op: String = "имя операции", "operation name";
        about: String = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        schema: Option<Value> = "схема полей", "field schema";
        #[serde(skip_serializing_if = "Option::is_none")]
        example: Option<Value> = "готовый пример", "ready example";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct TemplateInfo {
        name: String = "имя для поля new", "name for the new field";
        about: String = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct FormatInfo {
        kind: String = "вид документа", "document kind";
        extension: String = "расширение файла", "file extension";
        address: String = "как записывать адреса", "how to write addresses";
        create: bool = "можно создать новый документ", "a new document can be created";
        templates: Vec<TemplateInfo> = "готовые шаблоны для нового документа", "ready templates for a new document";
        exports: Vec<String> = "форматы команды export", "formats of the export command";
        operations: Vec<OperationSummary> = "доступные правки", "available edits";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct FunctionInfo {
        name: String = "английское имя", "English name";
        russian: String = "русское имя", "Russian name";
        category: String = "", "";
        syntax: String = "", "";
        since: String = "версия Excel", "Excel version";
        supported: bool = "вычисляется движком", "evaluated by the engine";
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String> = "почему не вычисляется", "why it is not evaluated";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct OcrInfo {
        available: bool = "Tesseract запускается и есть языки для распознавания", "Tesseract runs and has recognition languages";
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<String> = "", "";
        languages: Vec<String> = "", "";
    }
}

record! {
    /// Ограничения сборки и границы доступа.
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct Features {
        ocr: OcrInfo = "", "";
        formula_functions: usize = "сколько функций Excel вычисляется", "number of evaluated Excel functions";
        catalog_functions: usize = "сколько функций в реестре", "number of functions in the catalog";
        max_file_bytes: u64 = "", "";
        macros: bool = "макросы не выполняются никогда", "macros are never executed";
        network: bool = "обращений к сети нет", "there is no network access";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct CapabilitiesResult {
        product: String = "", "";
        version: String = "", "";
        schema: String = "версия контракта", "contract version";
        formats: Vec<FormatInfo> = "", "";
        features: Features = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        read_folders: Option<Vec<String>> = "откуда можно читать", "where reading is allowed";
        #[serde(skip_serializing_if = "Option::is_none")]
        write_folders: Option<Vec<String>> = "куда можно записывать копии", "where copies can be written";
        #[serde(skip_serializing_if = "Option::is_none")]
        functions: Option<Vec<FunctionInfo>> = "запрошенные функции", "the requested functions";
        #[serde(skip_serializing_if = "Option::is_none")]
        schemas: Option<Map<String, Value>> = "запрошенные схемы", "the requested schemas";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct InspectResult {
        path: String = "", "";
        kind: String = "вид документа", "document kind";
        revision: String = "SHA-256 файла, передаётся в preview и apply", "SHA-256 of the file, passed to preview and apply";
        size: u64 = "размер в байтах", "size in bytes";
        counts: Map<String, Value> = "число объектов", "object counts";
        outline: Vec<Item> = "заголовки, листы, слайды, страницы", "headings, sheets, slides, pages";
        outline_truncated: bool = "структура показана не полностью", "the outline is incomplete";
        properties: Map<String, Value> = "сведения о файле: название, автор, даты", "file details: title, author, dates";
        hidden: Map<String, Value> = "скрытые данные по видам для remove_hidden, other удалить нельзя", "hidden data by kind for remove_hidden, other cannot be removed";
        read_only: bool = "документ нельзя менять", "the document cannot be edited";
        has_macros: bool = "есть макросы, они не выполняются", "has macros, they are not run";
        #[serde(default, skip_serializing_if = "Option::is_none")]
        macros: Option<Vec<Item>> = "проект VBA: модули с процедурами и ссылки, код читает read по адресу модуля", "the VBA project: modules with procedures and references, read shows the code by module address";
        is_signed: bool = "подпись станет недействительной после правки", "editing invalidates the signature";
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signatures: Option<Vec<Map<String, Value>>> = "подписи PDF и их целостность, доверие к сертификату не проверяется", "PDF signatures and their integrity, trust in the certificate is not checked";
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<Map<String, Value>> = "проект LaTeX: main, files и problems с kind, path, line и message", "the LaTeX project: main, files and problems with kind, path, line and message";
        external_links: usize = "внешние источники, обращений к ним нет", "external sources, never contacted";
        warnings: Vec<String> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ReadResult {
        path: String = "", "";
        revision: String = "", "";
        items: Vec<Map<String, Value>> = "части документа с адресами", "addressed parts of the document";
        truncated: bool = "есть продолжение", "there is more";
        #[serde(skip_serializing_if = "Option::is_none")]
        next_cursor: Option<String> = "передать в cursor", "pass it as cursor";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Match {
        at: String = "адрес", "address";
        kind: String = "", "";
        context: String = "текст вокруг совпадения", "text around the match";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SearchResult {
        path: String = "", "";
        revision: String = "", "";
        matches: Vec<Match> = "", "";
        truncated: bool = "есть продолжение", "there is more";
        #[serde(skip_serializing_if = "Option::is_none")]
        next_cursor: Option<String> = "передать в cursor", "pass it as cursor";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SpellingMistake {
        at: String = "адрес", "address";
        word: String = "", "";
        occurrence: usize = "номер слова в тексте по адресу, подходит для replace_text", "number of the word in the text at the address, fits replace_text";
        context: String = "текст вокруг слова", "text around the word";
        suggestions: Vec<String> = "замены, лучшие первыми", "replacements, best first";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SpellingResult {
        path: String = "", "";
        revision: String = "", "";
        mistakes: Vec<SpellingMistake> = "", "";
        truncated: bool = "есть продолжение", "there is more";
        #[serde(skip_serializing_if = "Option::is_none")]
        next_cursor: Option<String> = "передать в cursor", "pass it as cursor";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct PreviewImage {
        page: usize = "номер слайда", "slide number";
        mime_type: String = "формат изображения", "image format";
        size: u64 = "размер PNG в байтах", "PNG size in bytes";
        data: String = "PNG в base64", "base64-encoded PNG";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct PreviewResult {
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String> = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        revision: Option<String> = "ревизия, для которой собран план", "revision the plan belongs to";
        changes: Vec<Change> = "что изменят операции", "what the operations change";
        consequences: Vec<Change> = "что изменится вслед за ними", "what changes as a result";
        changes_truncated: bool = "перечень показан не полностью", "the list is incomplete";
        warnings: Vec<String> = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        image: Option<PreviewImage> = "визуальный результат правок", "visual result of the edits";
        checked: Vec<Checked> = "проверенные ожидания", "checked expectations";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct ApplyResult {
        path: String = "новая копия", "the new copy";
        revision: String = "ревизия копии", "revision of the copy";
        size: u64 = "размер в байтах", "size in bytes";
        repeated: bool = "копия уже была записана этим запросом", "this request had already written the copy";
        changes: Vec<Change> = "выполненные правки", "applied changes";
        consequences: Vec<Change> = "что изменилось вслед за ними", "what changed as a result";
        changes_truncated: bool = "перечень показан не полностью", "the list is incomplete";
        warnings: Vec<String> = "", "";
        checked: Vec<Checked> = "проверенные ожидания", "checked expectations";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Checked {
        at: String = "", "";
        expected: String = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        actual: Option<String> = "прочитанное значение, если оно другое", "the value found, when it differs";
        ok: bool = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct Preserved {
        unchanged_parts: usize = "части файла без изменений", "untouched parts of the file";
        changed_parts: Vec<String> = "", "";
        added_parts: Vec<String> = "", "";
        removed_parts: Vec<String> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct VerifyResult {
        path: String = "", "";
        kind: String = "", "";
        revision: String = "", "";
        ok: bool = "файл читается и все ожидания выполнены", "the file is readable and every expectation holds";
        checked: Vec<Checked> = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        differences: Option<Vec<Difference>> = "отличия текста и формул от исходника", "text and formula differences from the source";
        differences_truncated: bool = "перечень показан не полностью", "the list is incomplete";
        #[serde(skip_serializing_if = "Option::is_none")]
        preserved: Option<Preserved> = "сохранность частей файла", "what was kept in the file";
        warnings: Vec<String> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct ExportedFile {
        path: String = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<usize> = "номер страницы, если на каждую свой файл", "page number, when every page has its own file";
        revision: String = "", "";
        size: u64 = "размер в байтах", "size in bytes";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct ExportResult {
        source: String = "", "";
        source_revision: String = "", "";
        format: String = "", "";
        files: Vec<ExportedFile> = "новые файлы по порядку страниц", "new files in page order";
        repeated: bool = "такие же файлы уже были записаны", "the same files had already been written";
        warnings: Vec<String> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct MergedFile {
        path: String = "", "";
        record: usize = "номер строки данных с единицы", "data row number, starting from 1";
        revision: String = "", "";
        size: u64 = "размер в байтах", "size in bytes";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct MergeResult {
        source: String = "", "";
        source_revision: String = "", "";
        data: String = "", "";
        data_revision: String = "", "";
        count: usize = "сколько документов готово", "how many documents are ready";
        files: Vec<MergedFile> = "новые файлы по порядку строк, не больше 100", "new files in row order, at most 100";
        files_truncated: bool = "", "";
        missing: Vec<String> = "поля без столбца в таблице, остались полями", "fields without a column, left as fields";
        repeated: bool = "такие же файлы уже были записаны", "the same files had already been written";
        warnings: Vec<String> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct CompareResult {
        path: String = "новый файл", "the new file";
        revision: String = "", "";
        size: u64 = "размер в байтах", "size in bytes";
        source_revision: String = "", "";
        with_revision: String = "", "";
        insertions: usize = "сколько вставок отмечено", "how many insertions are marked";
        deletions: usize = "сколько удалений отмечено", "how many deletions are marked";
        warnings: Vec<String> = "что не удалось отметить и другие предупреждения", "what could not be marked and other warnings";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SnapshotResult {
        path: String = "", "";
        revision: String = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        image: Option<String> = "адрес изображения или штампа PDF", "PDF image or stamp address";
        page: usize = "", "";
        size: u64 = "размер PNG в байтах", "PNG size in bytes";
        mime_type: String = "", "";
        /// В MCP изображение передаётся отдельным блоком, поэтому поле пустое.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        data: String = "PNG в Base64, в MCP — блок image", "PNG in Base64, an image block in MCP";
    }
}

/// Описание ошибки в ответе.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorReport {
    pub code: String,
    pub message: String,
    /// Имеет ли смысл повторить тот же запрос.
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<usize>,
    /// Текущая ревизия файла, если запрос относился к другой.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reread: Vec<String>,
}

impl ErrorReport {
    pub fn new(failure: &Failure, language: Language) -> Self {
        Self {
            code: failure.code.id().to_owned(),
            message: failure.localize(language),
            retryable: failure.code.is_retryable(),
            edit: failure.edit,
            revision: failure.revision.clone(),
            reread: failure.reread.clone(),
        }
    }
}

impl Described for ErrorReport {
    fn schema(language: Language) -> Value {
        let codes = ro_commands::ErrorCode::ALL.map(ro_commands::ErrorCode::id);
        json!({
            "type": "object",
            "properties": {
                "code": {"type": "string", "enum": codes},
                "message": {"type": "string"},
                "retryable": {"type": "boolean"},
                "edit": {
                    "type": "integer",
                    "description": language.pick("номер операции с нуля", "operation index from 0"),
                },
                "revision": {
                    "type": "string",
                    "description": language.pick("текущая ревизия файла", "current file revision"),
                },
                "reread": {"type": "array", "items": {"type": "string"}},
            },
            "required": ["code", "message", "retryable"],
            "additionalProperties": false,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Done,
    Failed,
    /// Не выполнено задание, от которого зависит это.
    Skipped,
    Cancelled,
}

impl Described for ItemStatus {
    fn schema(_: Language) -> Value {
        json!({"type": "string", "enum": ["done", "failed", "skipped", "cancelled"]})
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct ItemResult {
        id: String = "", "";
        status: ItemStatus = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<ApplyResult> = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<ErrorReport> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct BatchResult {
        ok: bool = "выполнены все задания", "every item is done";
        items: Vec<ItemResult> = "", "";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct FolderItem {
        path: String = "", "";
        status: ItemStatus = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<u64> = "размер в перечне", "size in a listing";
        #[serde(skip_serializing_if = "Vec::is_empty")]
        outputs: Vec<String> = "новые файлы", "new files";
        #[serde(skip_serializing_if = "Option::is_none")]
        changes: Option<usize> = "сколько изменений в копии, не больше 50", "how many changes the copy has, at most 50";
        #[serde(skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<String> = "", "";
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<ErrorReport> = "", "";
    }
}

impl FolderItem {
    pub(crate) fn new(path: &std::path::Path) -> Self {
        Self {
            path: path.to_string_lossy().into_owned(),
            status: ItemStatus::Done,
            size: None,
            outputs: Vec::new(),
            changes: None,
            warnings: Vec::new(),
            error: None,
        }
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize)]
    pub struct FolderResult {
        path: String = "", "";
        ok: bool = "все файлы обработаны", "every file is done";
        files: Vec<FolderItem> = "", "";
        truncated: bool = "показаны не все файлы, сузьте match", "not every file is listed, narrow match";
    }
}

/// Что человек решил о предложении.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Waiting,
    Accepted,
    Rejected,
    /// Документ изменился раньше, чем человек решил.
    Outdated,
}

impl Described for Decision {
    fn schema(language: Language) -> Value {
        json!({
            "type": "string",
            "enum": ["waiting", "accepted", "rejected", "outdated"],
            "description": language.pick(
                "waiting — повторите тот же запрос позже, outdated — документ изменился, прочитайте его заново",
                "waiting — repeat the same request later, outdated — the document has changed, read it again",
            ),
        })
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct TabInfo {
        path: String = "передаётся в path других команд", "passed as path to other commands";
        name: String = "", "";
        kind: String = "вид документа", "document kind";
        active: bool = "на экране сейчас эта вкладка", "this tab is on screen now";
        unsaved: bool = "есть несохранённые правки", "has unsaved changes";
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<String> = "файл на диске, может отставать от вкладки", "file on disk, may be older than the tab";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct TabsResult {
        tabs: Vec<TabInfo> = "вкладки, доступ к которым дал пользователь", "tabs the user has given access to";
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String> = "почему список пуст", "why the list is empty";
    }
}

record! {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ProposeResult {
        path: String = "", "";
        revision: String = "ревизия, к которой относится предложение", "revision the suggestion belongs to";
        decision: Decision = "", "";
        changes: Vec<Change> = "что изменят операции", "what the operations change";
        consequences: Vec<Change> = "что изменится вслед за ними", "what changes as a result";
        changes_truncated: bool = "перечень показан не полностью", "the list is incomplete";
        warnings: Vec<String> = "", "";
        checked: Vec<Checked> = "проверенные ожидания", "checked expectations";
    }
}

/// Ответ одной из команд.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Response {
    Capabilities(Box<CapabilitiesResult>),
    Inspect(Box<InspectResult>),
    Read(ReadResult),
    Search(SearchResult),
    Spelling(SpellingResult),
    Preview(PreviewResult),
    Apply(ApplyResult),
    Batch(BatchResult),
    Verify(VerifyResult),
    Export(ExportResult),
    Merge(MergeResult),
    Compare(CompareResult),
    Snapshot(Box<SnapshotResult>),
    Folder(FolderResult),
    Tabs(TabsResult),
    Propose(ProposeResult),
}

impl Response {
    /// Ответ окна о вкладке.
    pub(crate) fn read(tool: &str, value: Value) -> Option<Self> {
        let response = match tool {
            "inspect" => Self::Inspect(serde_json::from_value(value).ok()?),
            "read" => Self::Read(serde_json::from_value(value).ok()?),
            "search" => Self::Search(serde_json::from_value(value).ok()?),
            "spelling" => Self::Spelling(serde_json::from_value(value).ok()?),
            "preview" => Self::Preview(serde_json::from_value(value).ok()?),
            "snapshot" => Self::Snapshot(serde_json::from_value(value).ok()?),
            "tabs" => Self::Tabs(serde_json::from_value(value).ok()?),
            "propose" => Self::Propose(serde_json::from_value(value).ok()?),
            _ => return None,
        };
        Some(response)
    }

    /// Код завершения CLI. Ответ есть и тогда, когда часть работы не сделана.
    pub fn exit_code(&self) -> u8 {
        use ro_commands::ErrorCode;
        match self {
            Self::Verify(result) if !result.ok => ErrorCode::VerificationFailed.exit_code(),
            Self::Batch(result) if !result.ok => {
                let has = |status| result.items.iter().any(|item| item.status == status);
                if has(ItemStatus::Cancelled) {
                    ErrorCode::Cancelled.exit_code()
                } else {
                    ErrorCode::Partial.exit_code()
                }
            }
            Self::Folder(result) if !result.ok => {
                let mut files = result.files.iter();
                match files.any(|file| file.status == ItemStatus::Cancelled) {
                    true => ErrorCode::Cancelled.exit_code(),
                    false => ErrorCode::Partial.exit_code(),
                }
            }
            Self::Propose(result) => match result.decision {
                Decision::Waiting | Decision::Accepted => 0,
                Decision::Rejected => ErrorCode::Cancelled.exit_code(),
                Decision::Outdated => ErrorCode::Conflict.exit_code(),
            },
            _ => 0,
        }
    }
}
