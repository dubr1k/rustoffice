use std::collections::BTreeMap;

use ro_commands::Edit;
use ro_i18n::Language;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::described::record;
use crate::Failure;

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct CapabilitiesRequest {
        kind: Option<String> = "вид документа: writer, sheets, slides, markdown или pdf. Добавляет полные схемы операций", "document kind: writer, sheets, slides, markdown or pdf. Adds full operation schemas";
        functions: Option<Vec<String>> = "функции Excel, о которых нужны сведения", "Excel functions to describe";
        schemas: Option<Vec<String>> = "команды, для которых нужны схемы запроса и ответа", "commands whose request and response schemas are needed";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct InspectRequest {
        path: String = "путь к документу", "path to the document";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ReadRequest {
        path: String = "путь к документу", "path to the document";
        at: Option<String> = "адрес: p5:p9, Лист!A1:C3, s256 или #2, строки 10:20, страница 3, код vba:Module1. По умолчанию весь документ", "address: p5:p9, Sheet!A1:C3, s256 or #2, lines 10:20, page 3, code vba:Module1. The whole document by default";
        fields: Option<Vec<String>> = "нужные поля элементов, at возвращается всегда", "item fields to return, at is always included";
        revision: Option<String> = "ожидаемая ревизия", "expected revision";
        cursor: Option<String> = "next_cursor прошлого ответа", "next_cursor of the last response";
        max_bytes: Option<usize> = "предел порции в байтах, от 1024 до 1048576, обычно 32768", "page limit in bytes, 1024 to 1048576, 32768 by default";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct SearchRequest {
        path: String = "путь к документу", "path to the document";
        query: String = "искомый текст без учёта регистра", "text to find, case insensitive";
        at: Option<String> = "где искать, по умолчанию во всём документе", "where to look, the whole document by default";
        revision: Option<String> = "ожидаемая ревизия", "expected revision";
        cursor: Option<String> = "next_cursor прошлого ответа", "next_cursor of the last response";
        max_bytes: Option<usize> = "предел порции в байтах, от 1024 до 1048576, обычно 32768", "page limit in bytes, 1024 to 1048576, 32768 by default";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct SpellingRequest {
        path: String = "путь к документу", "path to the document";
        at: Option<String> = "что проверить, по умолчанию весь документ", "what to check, the whole document by default";
        ignore: Option<Vec<String>> = "верные слова, которых нет в словаре", "correct words the dictionary lacks";
        revision: Option<String> = "ожидаемая ревизия", "expected revision";
        cursor: Option<String> = "next_cursor прошлого ответа", "next_cursor of the last response";
        max_bytes: Option<usize> = "предел порции в байтах, как в search", "page limit in bytes, as in search";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    /// Правка одного документа. Предпросмотр и запись принимают один запрос.
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ChangeRequest {
        schema: Option<String> = "версия контракта из capabilities", "contract version from capabilities";
        path: Option<String> = "исходный документ, не меняется", "source document, never modified";
        new: Option<String> = "вместо path: writer, sheets, slides, markdown или шаблон из capabilities", "instead of path: writer, sheets, slides, markdown or a template from capabilities";
        revision: Option<String> = "ревизия исходника из inspect, обязательна вместе с path", "source revision from inspect, required with path";
        edits: Vec<Edit> = "операции по порядку, применяются вместе или никак", "operations in order, applied together or not at all";
        output: Option<String> = "путь новой копии, нужен для apply", "path of the new copy, needed for apply";
        key: Option<String> = "ключ операции: повтор с ним не создаёт вторую копию", "operation key: repeating it never creates a second copy";
        before: Option<Vec<String>> = "что должно быть в исходнике, вид адрес=значение", "what the source must contain, written as address=value";
        expect: Option<Vec<String>> = "ожидаемые значения в формате адрес=значение, проверяются и при повторе", "expected results as address=value, also checked on retry";
        #[serde(skip_serializing_if = "Option::is_none")]
        render_page: Option<usize> = "только preview: номер слайда для PNG, начиная с 1", "preview only: 1-based slide number to render as PNG";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    /// Значение из результата другого задания пакета.
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct SourceValue {
        item: String = "номер выполненного задания", "id of a finished item";
        at: String = "адрес в проверенной копии задания, изменившаяся копия даёт conflict", "address in the verified item output, a changed copy causes conflict";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct BatchItem {
        id: String = "номер задания, уникальный в пакете", "item id, unique within the batch";
        after: Option<Vec<String>> = "задания выше по списку, без которых это пропускается", "earlier items this one depends on";
        values: Option<BTreeMap<String, SourceValue>> = "метки в тексте операций, например {итог}, и откуда взять их значение", "marks in operation text, such as {total}, and where their values come from";
        path: Option<String> = "исходный документ, не меняется", "source document, never modified";
        new: Option<String> = "вместо path: writer, sheets, slides, markdown или шаблон из capabilities", "instead of path: writer, sheets, slides, markdown or a template from capabilities";
        revision: Option<String> = "ревизия исходника", "source revision";
        edits: Vec<Edit> = "операции по порядку", "operations in order";
        output: Option<String> = "путь новой копии", "path of the new copy";
        key: Option<String> = "ключ операции", "operation key";
        before: Option<Vec<String>> = "что должно быть в исходнике", "what the source must contain";
        expect: Option<Vec<String>> = "ожидаемые значения, проверяются и при повторе", "expected results, also checked on retry";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct BatchRequest {
        schema: Option<String> = "версия контракта из capabilities", "contract version from capabilities";
        items: Vec<BatchItem> = "задания, выполняются по порядку", "items, executed in order";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct VerifyRequest {
        path: String = "проверяемый документ", "document to verify";
        expect: Option<Vec<String>> = "ожидания вида адрес=значение", "expectations written as address=value";
        source: Option<String> = "исходник для перечня отличий", "source to list the differences from";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ExportRequest {
        path: String = "исходник", "source";
        output: String = "новый файл, серии PNG/JPEG/CSV/TSV нумеруются", "new file, numbered PNG/JPEG/CSV/TSV sets";
        format: Option<String> = "по расширению. Все pdf,png. PDF: txt,jpeg/jpg,docx,xlsx,xlsx_table,pptx,pptx_text (редактируемый текст),annotations (пометки в .txt),flat_pdf (свести пометки). Прочие pdfa. Markdown: html,docx. Writer: html,rtf,odt,doc. Sheets: ods,xlsb,xls,csv,tsv. Slides: odp,ppt. Apple: pages,numbers,keynote", "by extension. All pdf,png. PDF: txt,jpeg/jpg,docx,xlsx,xlsx_table,pptx,pptx_text (editable text),annotations (report .txt),flat_pdf (flatten annotations). Others pdfa. Markdown: html,docx. Writer: html,rtf,odt,doc. Sheets: ods,xlsb,xls,csv,tsv. Slides: odp,ppt. Apple: pages,numbers,keynote";
        pages: Option<String> = "страницы/листы 1-3,5,8-, обычно все видимые", "pages/sheets 1-3,5,8-, default all visible";
        process: Option<String> = "Копия PDF, мм: crop:5,5,5,5 size:210,297 split:50 color mono deskew book:left,8 book:right,-4.5 perspective:8,5,96,2,98,97,5,99 (% от левого верхнего угла по часовой стрелке) clean:5,5,5,5 compress:75", "PDF copy, mm: crop:5,5,5,5 size:210,297 split:50 color mono deskew book:left,8 book:right,-4.5 perspective:8,5,96,2,98,97,5,99 (% clockwise from top left) clean:5,5,5,5 compress:75";
        layout: Option<String> = "слайды slides, с заметками notes, на A4 handout2, handout3, handout4, handout6, handout9", "slides, notes (with notes), A4 handout2, handout3, handout4, handout6, handout9";
        dpi: Option<u32> = "PNG/JPEG и PDF→DOCX/PPTX 1–600, обычно 150", "PNG/JPEG and PDF→DOCX/PPTX 1–600, default 150";
        changes: Option<String> = "правки DOCX final, original, markup", "DOCX edits final, original, markup";
        revision: Option<String> = "ревизия исходника", "source revision";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct MergeRequest {
        path: String = "DOCX с полями MERGEFIELD, не меняется", "DOCX with MERGEFIELD fields, never modified";
        data: String = "XLSX с данными: первая строка — названия столбцов", "XLSX with the data: the first row holds column names";
        at: Option<String> = "лист или диапазон данных. По умолчанию первый видимый лист", "sheet or range with the data. The first visible sheet by default";
        output: String = "путь новых файлов .docx или .pdf. Столбцы в имени — в фигурных скобках: Письмо {Имя}.docx, иначе файлы получают номера", "path of the new .docx or .pdf files. Columns in the name go in braces: Letter {Name}.docx, otherwise files are numbered";
        revision: Option<String> = "ожидаемая ревизия DOCX", "expected DOCX revision";
        data_revision: Option<String> = "ожидаемая ревизия XLSX", "expected XLSX revision";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct CompareRequest {
        path: String = "первый DOCX: исходный или с исправлениями первого рецензента", "first DOCX: the original or the copy of the first reviewer";
        with: String = "второй DOCX: новая версия или экземпляр другого рецензента", "second DOCX: the new version or the copy of another reviewer";
        output: String = "путь нового DOCX с исправлениями", "path of the new DOCX with tracked changes";
        mode: Option<String> = "compare — отметить отличия второго от первого, combine — собрать исправления и примечания обоих. По умолчанию compare", "compare — mark how the second differs from the first, combine — collect the tracked changes and comments of both. compare by default";
        author: Option<String> = "подпись исправлений для compare", "author of the changes for compare";
        revision: Option<String> = "ожидаемая ревизия первого файла", "expected revision of the first file";
        with_revision: Option<String> = "ожидаемая ревизия второго файла", "expected revision of the second file";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct SnapshotRequest {
        path: String = "документ", "document";
        #[serde(skip_serializing_if = "Option::is_none")]
        image: Option<String> = "адрес из read (2/i1, a1), без page, dpi, changes", "PDF address from read (2/i1, a1), omit page, dpi, changes";
        page: Option<usize> = "страница, обычно 1", "page, default 1";
        dpi: Option<u32> = "1–200, обычно 96", "1–200, default 96";
        changes: Option<String> = "DOCX final, original, markup", "DOCX final, original, markup";
        revision: Option<String> = "ожидаемая ревизия", "expected revision";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct FolderRequest {
        path: String = "папка с документами", "folder with documents";
        r#match: Option<String> = "маски имён через запятую: *.docx, Отчёт*", "name masks separated by commas: *.docx, Report*";
        recursive: Option<bool> = "вместе с вложенными папками", "include nested folders";
        edits: Option<Vec<Edit>> = "одни и те же операции для каждого файла, как в apply. Пустой список переводит чужой формат в Office", "the same operations for every file, as in apply. An empty list converts a foreign format to Office";
        format: Option<String> = "вместо edits: формат экспорта, как в export", "instead of edits: export format, as in export";
        output: Option<String> = "папка для новых файлов с теми же именами", "folder for the new files, names are kept";
        key: Option<String> = "ключ операции для edits", "operation key for edits";
        expect: Option<Vec<String>> = "что проверить в каждой копии, вид адрес=значение", "what to check in every copy, written as address=value";
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct TabsRequest {
        language: Option<String> = "ru или en", "ru or en";
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ProposeRequest {
        path: String = "вкладка из tabs, например tab:7", "tab from tabs, such as tab:7";
        revision: String = "ревизия вкладки из inspect", "tab revision from inspect";
        edits: Vec<Edit> = "операции по порядку, как в apply", "operations in order, as in apply";
        key: String = "ключ предложения: повтор с ним узнаёт решение", "suggestion key: repeating it asks for the decision";
        note: Option<String> = "зачем эта правка, одна фраза для пользователя", "why the edit is needed, one sentence for the user";
        before: Option<Vec<String>> = "что должно быть в документе, вид адрес=значение", "what the document must contain, written as address=value";
        expect: Option<Vec<String>> = "что проверить в результате, вид адрес=значение", "what to check in the result, written as address=value";
        language: Option<String> = "ru или en", "ru or en";
    }
}

impl BatchItem {
    pub(crate) fn change(&self, language: Option<String>) -> ChangeRequest {
        ChangeRequest {
            schema: None,
            path: self.path.clone(),
            new: self.new.clone(),
            revision: self.revision.clone(),
            edits: self.edits.clone(),
            output: self.output.clone(),
            key: self.key.clone(),
            before: self.before.clone(),
            expect: self.expect.clone(),
            render_page: None,
            language,
        }
    }
}

/// Запрос одной из команд.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Capabilities(CapabilitiesRequest),
    Inspect(InspectRequest),
    Read(ReadRequest),
    Search(SearchRequest),
    Spelling(SpellingRequest),
    Preview(ChangeRequest),
    Apply(ChangeRequest),
    Batch(BatchRequest),
    Verify(VerifyRequest),
    Export(ExportRequest),
    Merge(MergeRequest),
    Compare(CompareRequest),
    Snapshot(SnapshotRequest),
    Folder(FolderRequest),
    Tabs(TabsRequest),
    Propose(ProposeRequest),
}

impl Request {
    /// Разбирает параметры команды. Незнакомые поля отклоняются: опечатка
    /// не должна остаться незамеченной.
    pub fn parse(tool: &str, parameters: Value) -> Result<Self, Failure> {
        fn read<T: for<'a> Deserialize<'a>>(value: Value) -> Result<T, Failure> {
            serde_json::from_value(value).map_err(|error| {
                // Текст библиотеки английский, но называет поле и место.
                Failure::with(ro_commands::ErrorCode::InvalidRequest, |language| {
                    let error = error.to_string();
                    ro_i18n::tr!(
                        language,
                        "запрос не разобран: {error}",
                        "the request was not understood: {error}"
                    )
                })
            })
        }
        let request = match tool {
            "capabilities" => Self::Capabilities(read(parameters)?),
            "inspect" => Self::Inspect(read(parameters)?),
            "read" => Self::Read(read(parameters)?),
            "search" => Self::Search(read(parameters)?),
            "spelling" => Self::Spelling(read(parameters)?),
            "preview" => Self::Preview(read(parameters)?),
            "apply" => Self::Apply(read(parameters)?),
            "batch" => Self::Batch(read(parameters)?),
            "verify" => Self::Verify(read(parameters)?),
            "export" => Self::Export(read(parameters)?),
            "merge" => Self::Merge(read(parameters)?),
            "compare" => Self::Compare(read(parameters)?),
            "snapshot" => Self::Snapshot(read(parameters)?),
            "folder" => Self::Folder(read(parameters)?),
            "tabs" => Self::Tabs(read(parameters)?),
            "propose" => Self::Propose(read(parameters)?),
            _ => {
                return Err(Failure::invalid(
                    "такой команды нет",
                    "there is no such command",
                ));
            }
        };
        match (request.language_tag(), request.language()) {
            (Some(_), None) => Err(Failure::invalid(
                "поле language: ru или en",
                "field language: ru or en",
            )),
            _ => Ok(request),
        }
    }

    /// Язык неразобранного запроса: на нём вызывающий ждёт и сообщение об
    /// ошибке в самом запросе.
    pub fn language_of(parameters: &Value) -> Option<Language> {
        Language::from_tag(parameters.get("language")?.as_str()?)
    }

    /// Язык, который запросил вызывающий.
    pub fn language(&self) -> Option<Language> {
        Language::from_tag(self.language_tag()?)
    }

    fn language_tag(&self) -> Option<&str> {
        let tag = match self {
            Self::Capabilities(request) => &request.language,
            Self::Inspect(request) => &request.language,
            Self::Read(request) => &request.language,
            Self::Search(request) => &request.language,
            Self::Spelling(request) => &request.language,
            Self::Preview(request) | Self::Apply(request) => &request.language,
            Self::Batch(request) => &request.language,
            Self::Verify(request) => &request.language,
            Self::Export(request) => &request.language,
            Self::Merge(request) => &request.language,
            Self::Compare(request) => &request.language,
            Self::Snapshot(request) => &request.language,
            Self::Folder(request) => &request.language,
            Self::Tabs(request) => &request.language,
            Self::Propose(request) => &request.language,
        };
        tag.as_deref()
    }

    /// Документ, о котором запрос.
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Capabilities(_) | Self::Batch(_) | Self::Tabs(_) => None,
            Self::Inspect(request) => Some(&request.path),
            Self::Read(request) => Some(&request.path),
            Self::Search(request) => Some(&request.path),
            Self::Spelling(request) => Some(&request.path),
            Self::Preview(request) | Self::Apply(request) => request.path.as_deref(),
            Self::Verify(request) => Some(&request.path),
            Self::Export(request) => Some(&request.path),
            Self::Merge(request) => Some(&request.path),
            Self::Compare(request) => Some(&request.path),
            Self::Snapshot(request) => Some(&request.path),
            Self::Folder(request) => Some(&request.path),
            Self::Propose(request) => Some(&request.path),
        }
    }
}
