use ro_i18n::{Language, Phrase};
use serde_json::{Value, json};

use super::{
    ApplyResult, BatchRequest, BatchResult, CapabilitiesRequest, CapabilitiesResult, ChangeRequest,
    CompareRequest, CompareResult, Described, ErrorReport, ExportRequest, ExportResult,
    FolderRequest, FolderResult, InspectRequest, InspectResult, MergeRequest, MergeResult,
    PreviewResult, ProposeRequest, ProposeResult, ReadRequest, ReadResult, SearchRequest,
    SearchResult, SnapshotRequest, SnapshotResult, SpellingRequest, SpellingResult, TabsRequest,
    TabsResult, VerifyRequest, VerifyResult,
};

/// Команда, одинаковая в CLI и MCP.
#[derive(Debug, Clone, Copy)]
pub struct Tool {
    /// Имя в CLI. В MCP к нему добавляется приставка `office_`.
    pub name: &'static str,
    pub title: Phrase,
    pub about: Phrase,
    /// Создаёт ли команда файлы.
    pub writes: bool,
    request: fn(Language) -> Value,
    result: fn(Language) -> Value,
}

impl Tool {
    pub fn request_schema(&self, language: Language) -> Value {
        (self.request)(language)
    }

    pub fn result_schema(&self, language: Language) -> Value {
        (self.result)(language)
    }

    pub fn find(name: &str) -> Option<&'static Self> {
        TOOLS.iter().find(|tool| tool.name == name)
    }

    /// Схемы запроса, ответа и ошибки.
    pub fn schemas(&self, language: Language) -> Value {
        json!({
            "request": self.request_schema(language),
            "result": self.result_schema(language),
            "error": ErrorReport::schema(language),
        })
    }
}

static TOOLS: [Tool; 16] = [
    Tool {
        name: "capabilities",
        title: Phrase::new("Возможности", "Capabilities"),
        about: Phrase::new(
            "Форматы, операции правки, границы доступа, OCR и функции Excel. С kind выдаёт схемы и примеры операций.",
            "Formats, edit operations, access limits, OCR and Excel functions. With kind it returns operation schemas and examples.",
        ),
        writes: false,
        request: CapabilitiesRequest::schema,
        result: CapabilitiesResult::schema,
    },
    Tool {
        name: "inspect",
        title: Phrase::new("Обзор документа", "Inspect a document"),
        about: Phrase::new(
            "Вид, ревизия и структура DOCX, XLSX, PPTX, PDF или Markdown. Начинайте с него: он даёт адреса и revision для правок.",
            "Kind, revision and outline of a DOCX, XLSX, PPTX, PDF or Markdown file. Start here: it gives addresses and the revision needed for edits.",
        ),
        writes: false,
        request: InspectRequest::schema,
        result: InspectResult::schema,
    },
    Tool {
        name: "read",
        title: Phrase::new("Чтение", "Read"),
        about: Phrase::new(
            "Содержимое по адресу: абзацы, ячейки с формулами и значениями, слайды, строки, страницы. Большой ответ продолжается по next_cursor.",
            "Content at an address: paragraphs, cells with formulas and values, slides, lines, pages. Large answers continue with next_cursor.",
        ),
        writes: false,
        request: ReadRequest::schema,
        result: ReadResult::schema,
    },
    Tool {
        name: "search",
        title: Phrase::new("Поиск", "Search"),
        about: Phrase::new(
            "Находит текст и возвращает адреса с коротким контекстом.",
            "Finds text and returns addresses with short context.",
        ),
        writes: false,
        request: SearchRequest::schema,
        result: SearchResult::schema,
    },
    Tool {
        name: "spelling",
        title: Phrase::new("Правописание", "Spelling"),
        about: Phrase::new(
            "Ошибки в русских и английских словах с адресами и подсказками. Код Markdown и итоги формул пропускает. Исправляют их операцией replace_text.",
            "Mistakes in Russian and English words with addresses and suggestions. Skips Markdown code and formula results. Fix them with replace_text.",
        ),
        writes: false,
        request: SpellingRequest::schema,
        result: SpellingResult::schema,
    },
    Tool {
        name: "preview",
        title: Phrase::new("Проверка правок", "Preview edits"),
        about: Phrase::new(
            "Проверяет правки на копии в памяти и показывает изменения и их следствия. На диск ничего не пишет.",
            "Checks edits on an in-memory copy and shows the changes and their consequences. Writes nothing to disk.",
        ),
        writes: false,
        request: change_schema,
        result: PreviewResult::schema,
    },
    Tool {
        name: "apply",
        title: Phrase::new("Запись копии", "Apply edits"),
        about: Phrase::new(
            "Применяет те же правки, что preview, и записывает новую проверенную копию в output. Исходник не меняется, существующий файл не заменяется.",
            "Applies the same edits as preview and writes a new verified copy to output. The source is never modified and an existing file is never replaced.",
        ),
        writes: true,
        request: ChangeRequest::schema,
        result: ApplyResult::schema,
    },
    Tool {
        name: "batch",
        title: Phrase::new("Пакет правок", "Batch edits"),
        about: Phrase::new(
            "Несколько документов за один вызов с зависимостями между заданиями. Значение из одной копии можно подставить в другую.",
            "Several documents in one call with dependencies between items. A value from one copy can be used in another.",
        ),
        writes: true,
        request: BatchRequest::schema,
        result: BatchResult::schema,
    },
    Tool {
        name: "verify",
        title: Phrase::new("Проверка результата", "Verify a result"),
        about: Phrase::new(
            "Заново открывает файл, сверяет ожидаемые значения и перечисляет отличия от исходника.",
            "Opens the file again, checks the expected values and lists the differences from the source.",
        ),
        writes: false,
        request: VerifyRequest::schema,
        result: VerifyResult::schema,
    },
    Tool {
        name: "export",
        title: Phrase::new("Экспорт", "Export"),
        about: Phrase::new(
            "Новые файлы PDF, PNG, из PDF также TXT, из Markdown HTML и DOCX.",
            "Creates PDF or PNG files, also TXT from PDF, HTML and DOCX from Markdown.",
        ),
        writes: true,
        request: ExportRequest::schema,
        result: ExportResult::schema,
    },
    Tool {
        name: "merge",
        title: Phrase::new("Рассылка", "Mail merge"),
        about: Phrase::new(
            "Собирает из DOCX с полями MERGEFIELD и таблицы XLSX по документу DOCX или PDF на каждую строку. Файлы новые, исходники не меняются.",
            "Builds one DOCX or PDF per table row from a DOCX with MERGEFIELD fields and an XLSX. The files are new, the sources are never modified.",
        ),
        writes: true,
        request: MergeRequest::schema,
        result: MergeResult::schema,
    },
    Tool {
        name: "compare",
        title: Phrase::new("Сравнение документов", "Compare documents"),
        about: Phrase::new(
            "Записывает новый DOCX, где отличия двух документов или правки двух рецензентов отмечены исправлениями.",
            "Writes a new DOCX where the differences of two documents, or the edits of two reviewers, are tracked changes.",
        ),
        writes: true,
        request: CompareRequest::schema,
        result: CompareResult::schema,
    },
    Tool {
        name: "snapshot",
        title: Phrase::new("Снимок", "Snapshot"),
        about: Phrase::new(
            "PNG до 4 МиБ. Страница, слайд, лист или по image весь растр PDF с обрезанными краями.",
            "PNG up to 4 MiB. Page, slide, sheet or, with image, a full PDF bitmap including cropped edges.",
        ),
        writes: false,
        request: |language| {
            let mut schema = SnapshotRequest::schema(language);
            schema["not"] = json!({
                "required": ["image"],
                "anyOf": [{"required": ["page"]}, {"required": ["dpi"]}, {"required": ["changes"]}]
            });
            schema
        },
        result: SnapshotResult::schema,
    },
    Tool {
        name: "folder",
        title: Phrase::new("Вся папка", "Whole folder"),
        about: Phrase::new(
            "Одна работа для всех документов папки. Без edits и format — перечень файлов. С ними пишет новые файлы в output, статус у каждого файла свой.",
            "One job for every document of a folder. Without edits and format it lists the files. With them it writes new files to output, each file has its own status.",
        ),
        writes: true,
        request: FolderRequest::schema,
        result: FolderResult::schema,
    },
    Tool {
        name: "tabs",
        title: Phrase::new("Открытые вкладки", "Open tabs"),
        about: Phrase::new(
            "Вкладки окна RustOffice, которые пользователь открыл агенту. Их path понимают inspect, read, search, spelling, snapshot, preview и propose.",
            "Tabs of the RustOffice window the user has opened to the agent. Their path works in inspect, read, search, spelling, snapshot, preview and propose.",
        ),
        writes: false,
        request: TabsRequest::schema,
        result: TabsResult::schema,
    },
    Tool {
        name: "propose",
        title: Phrase::new("Предложить правки", "Suggest edits"),
        about: Phrase::new(
            "Показывает правки открытой вкладки пользователю и ждёт решения. Применяет их он сам, одним шагом отмены. На waiting повторите тот же запрос.",
            "Shows edits of an open tab to the user and waits for the decision. The user applies them, as one undo step. On waiting repeat the same request.",
        ),
        writes: true,
        request: ProposeRequest::schema,
        result: ProposeResult::schema,
    },
];

/// Имена операций перечислены там, где с них начинают. Повтор в каждом
/// инструменте занял бы контекст модели.
fn change_schema(language: Language) -> Value {
    let names: std::collections::BTreeSet<&str> = ro_commands::operations()
        .iter()
        .map(|info| info.name)
        .collect();
    let mut schema = ChangeRequest::schema(language);
    schema["properties"]["edits"]["items"]["properties"]["op"]["enum"] = json!(names);
    schema
}

pub fn tools() -> &'static [Tool] {
    &TOOLS
}
