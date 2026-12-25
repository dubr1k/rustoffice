//! Справка и список ключей.

use ro_agent_access::{Tool, tools};
use ro_arguments::{Flag, describe};
use ro_commands::ErrorCode;
use ro_i18n::{Language, Phrase};

const FOLDER: Phrase = Phrase::new("папка", "folder");
const FILE: Phrase = Phrase::new("файл", "file");

pub const FLAGS: &[Flag] = &[
    Flag::switch("json", Phrase::new("ответ в JSON", "answer in JSON")),
    Flag::switch(
        "jsonl",
        Phrase::new(
            "по строке JSON на каждое задание пакета",
            "one JSON line per batch item",
        ),
    ),
    Flag::switch(
        "quiet",
        Phrase::new(
            "без хода работы и текстовой копии ошибок JSON",
            "omit progress and text copies of JSON errors",
        ),
    ),
    Flag::with(
        "at",
        Phrase::new("адрес", "address"),
        Phrase::new(
            "часть документа: p5:p9, Лист!A1:C3, s256, 10:20",
            "part of the document: p5:p9, Sheet!A1:C3, s256, 10:20",
        ),
    ),
    Flag::with(
        "range",
        Phrase::new("адрес", "address"),
        Phrase::new("то же, что --at", "same as --at"),
    ),
    Flag::with(
        "fields",
        Phrase::new("список", "list"),
        Phrase::new("поля через запятую", "comma separated fields"),
    ),
    Flag::with(
        "ignore",
        Phrase::new("слово", "word"),
        Phrase::new(
            "не считать ошибкой, можно повторять",
            "do not report, repeatable",
        ),
    ),
    Flag::with(
        "revision",
        Phrase::new("ревизия", "revision"),
        Phrase::new("ожидаемая ревизия файла", "expected file revision"),
    ),
    Flag::with(
        "data-revision",
        Phrase::new("ревизия", "revision"),
        Phrase::new(
            "ожидаемая ревизия таблицы рассылки",
            "expected revision of the merge table",
        ),
    ),
    Flag::with(
        "with-revision",
        Phrase::new("ревизия", "revision"),
        Phrase::new(
            "ожидаемая ревизия второго документа",
            "expected revision of the second document",
        ),
    ),
    Flag::with(
        "mode",
        Phrase::new("вид", "mode"),
        Phrase::new(
            "compare — отличия, combine — правки двух рецензентов",
            "compare — differences, combine — edits of two reviewers",
        ),
    ),
    Flag::with(
        "author",
        Phrase::new("имя", "name"),
        Phrase::new("подпись исправлений", "author of tracked changes"),
    ),
    Flag::with(
        "cursor",
        Phrase::new("курсор", "cursor"),
        Phrase::new("продолжить выдачу", "continue a long answer"),
    ),
    Flag::with(
        "max-bytes",
        Phrase::new("число", "number"),
        Phrase::new("предел порции в байтах JSON", "page limit in JSON bytes"),
    ),
    Flag::with(
        "request",
        FILE,
        Phrase::new(
            "запрос в JSON, «-» читает стандартный ввод",
            "request in JSON, \"-\" reads standard input",
        ),
    ),
    Flag::with(
        "expect",
        Phrase::new("адрес=значение", "address=value"),
        Phrase::new(
            "ожидаемое значение, можно повторять",
            "expected value, repeatable",
        ),
    ),
    Flag::with(
        "source",
        FILE,
        Phrase::new("исходник для сравнения", "source to compare with"),
    ),
    Flag::with(
        "format",
        Phrase::new("формат", "format"),
        Phrase::new(
            "pdf, png, html, docx. Из PDF также txt, jpeg/jpg, flat_pdf, xlsx, xlsx_table, pptx, pptx_text (редактируемый текст), annotations (отчёт о пометках в .txt)",
            "pdf, png, html, docx. From PDF also txt, jpeg/jpg, flat_pdf, xlsx, xlsx_table, pptx, pptx_text (editable text), annotations (annotation report in .txt)",
        ),
    ),
    Flag::with(
        "process",
        Phrase::new("действие", "action"),
        Phrase::new(
            "полная копия PDF, мм слева, сверху, справа, снизу: crop:5,5,5,5 size:210,297 split:50 color mono deskew book:left,8 book:right,-4.5 perspective:8,5,96,2,98,97,5,99 (% от левого верхнего угла по часовой стрелке) clean:5,5,5,5 compress:75",
            "full PDF copy, mm left, top, right, bottom: crop:5,5,5,5 size:210,297 split:50 color mono deskew book:left,8 book:right,-4.5 perspective:8,5,96,2,98,97,5,99 (% clockwise from top left) clean:5,5,5,5 compress:75",
        ),
    ),
    Flag::with(
        "pages",
        Phrase::new("список", "list"),
        Phrase::new("страницы: 1-3,5,8-", "pages: 1-3,5,8-"),
    ),
    Flag::with(
        "image",
        Phrase::new("адрес", "address"),
        Phrase::new(
            "изображение PDF (2/i1) или штамп (a1), без --page, --dpi и --changes",
            "PDF image (2/i1) or stamp (a1), without --page, --dpi or --changes",
        ),
    ),
    Flag::with(
        "page",
        Phrase::new("номер", "number"),
        Phrase::new("страница снимка", "page of the snapshot"),
    ),
    Flag::with(
        "match",
        Phrase::new("маски", "masks"),
        Phrase::new(
            "имена файлов папки: \"*.docx, Отчёт*\"",
            "file names in the folder: \"*.docx, Report*\"",
        ),
    ),
    Flag::switch(
        "recursive",
        Phrase::new("вместе с вложенными папками", "include nested folders"),
    ),
    Flag::with(
        "layout",
        Phrase::new("вид", "view"),
        Phrase::new(
            "раскладка слайдов: slides, notes, handout2, handout3, handout4, handout6, handout9",
            "slide layout: slides, notes, handout2, handout3, handout4, handout6, handout9",
        ),
    ),
    Flag::with(
        "dpi",
        Phrase::new("число", "number"),
        Phrase::new(
            "точек на дюйм для PNG/JPEG и страниц PDF в DOCX/PPTX",
            "dots per inch in PNG/JPEG and PDF pages in DOCX/PPTX",
        ),
    ),
    Flag::with(
        "changes",
        Phrase::new("вид", "view"),
        Phrase::new(
            "исправления DOCX: final, original, markup",
            "tracked changes in DOCX: final, original, markup",
        ),
    ),
    Flag::with(
        "kind",
        Phrase::new("вид", "kind"),
        Phrase::new(
            "writer, sheets, slides, markdown, pdf",
            "writer, sheets, slides, markdown, pdf",
        ),
    ),
    Flag::with(
        "function",
        Phrase::new("имя", "name"),
        Phrase::new(
            "функция Excel, можно повторять",
            "Excel function, repeatable",
        ),
    ),
    Flag::with(
        "schema",
        Phrase::new("команда", "command"),
        Phrase::new(
            "схемы команды, можно повторять",
            "schemas of a command, repeatable",
        ),
    ),
    Flag::with(
        "allow-read",
        FOLDER,
        Phrase::new("ограничить чтение папкой", "limit reading to a folder"),
    ),
    Flag::with(
        "allow-write",
        FOLDER,
        Phrase::new("ограничить запись папкой", "limit writing to a folder"),
    ),
    Flag::with(
        "passwords",
        Phrase::new("файл", "file"),
        Phrase::new(
            "пароли документов, по одному в строке",
            "document passwords, one per line",
        ),
    ),
    Flag::with(
        "state",
        FOLDER,
        Phrase::new("журнал ключей операций", "journal of operation keys"),
    ),
    Flag::with(
        "lang",
        Phrase::new("ru|en", "ru|en"),
        Phrase::new("язык ответов и формул", "language of answers and formulas"),
    ),
    Flag::switch("help", Phrase::new("справка", "help")),
    Flag::switch("version", Phrase::new("версия", "version")),
];

/// Ключи, понятные любой команде.
const SHARED: &[&str] = &[
    "request",
    "json",
    "jsonl",
    "quiet",
    "allow-read",
    "allow-write",
    "passwords",
    "state",
    "lang",
    "help",
    "version",
];

/// Как вызывать команду и какие ключи ей нужны.
fn usage(name: &str) -> (Phrase, &'static [&'static str]) {
    match name {
        "capabilities" => (Phrase::new("", ""), &["kind", "function", "schema"]),
        "inspect" => (Phrase::new("<файл>", "<file>"), &[]),
        "read" => (
            Phrase::new("<файл>", "<file>"),
            &["at", "range", "fields", "revision", "cursor", "max-bytes"],
        ),
        "search" => (
            Phrase::new("<файл> <текст>", "<file> <text>"),
            &["at", "range", "revision", "cursor", "max-bytes"],
        ),
        "spelling" => (
            Phrase::new("<файл>", "<file>"),
            &["at", "range", "ignore", "revision", "cursor", "max-bytes"],
        ),
        "verify" => (Phrase::new("<файл>", "<file>"), &["expect", "source"]),
        "export" => (
            Phrase::new("<файл> <новый файл>", "<file> <new file>"),
            &[
                "format", "pages", "process", "layout", "dpi", "changes", "revision",
            ],
        ),
        "compare" => (
            Phrase::new(
                "<первый> <второй> <новый файл>",
                "<first> <second> <new file>",
            ),
            &["mode", "author", "revision", "with-revision"],
        ),
        "snapshot" => (
            Phrase::new("<файл>", "<file>"),
            &["page", "image", "dpi", "changes", "revision"],
        ),
        "folder" => (
            Phrase::new("<папка> [папка копий]", "<folder> [output folder]"),
            &["match", "recursive", "format"],
        ),
        "tabs" => (Phrase::new("", ""), &[]),
        "merge" => (
            Phrase::new(
                "<документ> <таблица> <новые файлы>",
                "<document> <table> <new files>",
            ),
            &["at", "revision", "data-revision"],
        ),
        _ => (Phrase::new("--request <файл>", "--request <file>"), &[]),
    }
}

/// Подходит ли ключ команде.
pub fn accepts(tool: &Tool, flag: &str) -> bool {
    SHARED.contains(&flag) || usage(tool.name).1.contains(&flag)
}

pub fn page(tool: Option<&Tool>, language: Language) -> String {
    let pick = |names: &[&str]| -> String {
        let flags: Vec<Flag> = FLAGS
            .iter()
            .filter(|flag| names.contains(&flag.name))
            .copied()
            .collect();
        describe(&flags, language)
    };
    let shared = language.pick("Общие ключи", "Common options");
    let call = language.pick("Вызов", "Usage");
    if let Some(tool) = tool {
        let (values, own) = usage(tool.name);
        let about = tool.about.get(language);
        let values = values.get(language);
        let own = match own.is_empty() {
            true => String::new(),
            false => format!("\n{}:\n{}", language.pick("Ключи", "Options"), pick(own)),
        };
        return format!(
            "{about}\n\n{call}: rustoffice {} {values}\n{own}\n{shared}:\n{}",
            tool.name,
            pick(SHARED)
        );
    }
    let width = tools()
        .iter()
        .map(|tool| tool.name.len())
        .max()
        .unwrap_or(0);
    let commands: String = tools()
        .iter()
        .map(|tool| format!("  {:width$}  {}\n", tool.name, tool.about.get(language)))
        .collect();
    let codes: Vec<String> = ErrorCode::ALL
        .iter()
        .map(|code| format!("{} {}", code.exit_code(), code.id()))
        .collect();
    format!(
        "{}\n\n{call}: rustoffice <{}>\n\n{}:\n{commands}\n{shared}:\n{}\n{}: 0 ok, {}\n",
        language.pick(
            "RustOffice by dubr1k. Документы DOCX, XLSX, PPTX, PDF и Markdown из терминала.",
            "RustOffice by dubr1k. DOCX, XLSX, PPTX, PDF and Markdown documents from the terminal.",
        ),
        language.pick("команда", "command"),
        language.pick("Команды", "Commands"),
        pick(SHARED),
        language.pick("Коды завершения", "Exit codes"),
        codes.join(", "),
    )
}
