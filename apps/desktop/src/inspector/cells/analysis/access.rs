//! Источники запроса за пределами книги. Закрытое обращение запоминается:
//! окно показывает его пользователю и повторяет расчёт только с разрешением.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use egui::{Button, ComboBox, TextEdit, Ui};
use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, tr};
use ro_mashup::{
    DatabaseRequest, Fault, FileEntry, PageNode, PageTable, PdfRequest, PdfTable, Table, WebRequest,
};
use ro_sheets::{QueryAccess, Workbook};
use ro_tasks::Cancel;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::database::{Bases, Place};

const MAX_BYTES: u64 = 256 << 20;
/// Больше файлов одной папки запрос не получит.
const MAX_FILES: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outside {
    File(PathBuf),
    Folder(PathBuf),
    /// Сайт целиком: схема, узел и порт.
    Site(String),
    /// База данных: вместо простого согласия нужны имя и пароль.
    Database(Place),
}

impl Outside {
    pub fn question(&self, language: Language) -> String {
        match self {
            Self::File(path) => {
                let path = path.display();
                tr!(
                    language,
                    "Запрос хочет прочитать файл {path}",
                    "The query wants to read the file {path}"
                )
            }
            Self::Folder(path) => {
                let path = path.display();
                tr!(
                    language,
                    "Запрос хочет прочитать папку {path}",
                    "The query wants to read the folder {path}"
                )
            }
            Self::Site(site) => tr!(
                language,
                "Запрос хочет обратиться к {site}. Сайт увидит адрес и параметры запроса.",
                "The query wants to contact {site}. The site will see the request address and parameters."
            ),
            Self::Database(place) => place.question(language),
        }
    }
}

pub(super) struct Access {
    pub allowed: Vec<Outside>,
    pub asked: Mutex<Vec<Outside>>,
    pub options: OpenOptions,
    pub cancel: Cancel,
    pub bases: Bases,
}

fn failed(what: &str, error: impl std::fmt::Display) -> Fault {
    Fault::source(format!("{what}: {error}"), format!("{what}: {error}"))
}

/// Схема и узел адреса без имени пользователя и пути.
fn site(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_lowercase();
    if !matches!(&*scheme, "http" | "https") {
        return None;
    }
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    // Имя пользователя в адресе маскирует настоящий узел.
    if host.is_empty() || host.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{}", host.to_lowercase()))
}

impl Access {
    fn check(&self, wanted: Outside) -> Result<(), Fault> {
        if self.allowed.contains(&wanted) {
            return Ok(());
        }
        Err(self.ask(wanted))
    }

    fn ask(&self, wanted: Outside) -> Fault {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if !asked.contains(&wanted) {
            asked.push(wanted.clone());
        }
        let (russian, english) = (
            wanted.question(Language::Russian),
            wanted.question(Language::English),
        );
        Fault::source(russian, english)
    }

    fn collect(
        &self,
        folder: &Path,
        is_deep: bool,
        output: &mut Vec<FileEntry>,
    ) -> Result<(), Fault> {
        let place = folder.display().to_string();
        let mut paths: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|error| failed(&place, error))?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        paths.sort();
        for path in paths {
            // Ссылка могла бы вывести чтение за пределы разрешённой папки.
            let Ok(kind) = fs::symlink_metadata(&path) else {
                continue;
            };
            if kind.is_dir() && is_deep {
                self.collect(&path, is_deep, output)?;
            }
            if !kind.is_file() || kind.len() > MAX_BYTES {
                continue;
            }
            if output.len() >= MAX_FILES || self.cancel.is_cancelled() {
                return Err(failed(&place, "too many files"));
            }
            let name = path.file_name().unwrap_or_default();
            output.push(FileEntry {
                name: name.to_string_lossy().into_owned(),
                folder: format!("{place}{}", std::path::MAIN_SEPARATOR),
                content: Some(fs::read(&path).map_err(|error| failed(&place, error))?),
                created: None,
                modified: None,
            });
        }
        Ok(())
    }
}

impl QueryAccess for Access {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        let place = PathBuf::from(path);
        self.check(Outside::File(place.clone()))?;
        let size = fs::metadata(&place).map_err(|error| failed(path, error))?;
        if size.len() > MAX_BYTES {
            return Err(failed(path, "> 256 MiB"));
        }
        fs::read(&place).map_err(|error| failed(path, error))
    }

    fn read_folder(&self, path: &str, is_deep: bool) -> Result<Vec<FileEntry>, Fault> {
        let place = PathBuf::from(path);
        self.check(Outside::Folder(place.clone()))?;
        let mut output = Vec::new();
        self.collect(&place, is_deep, &mut output)?;
        Ok(output)
    }

    fn fetch(&self, request: &WebRequest) -> Result<Vec<u8>, Fault> {
        let Some(site) = site(&request.url) else {
            return Err(Fault::source(
                "нужен адрес http или https без имени пользователя",
                "an http or https address without a user name is required",
            ));
        };
        self.check(Outside::Site(site.clone()))?;
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        // Перенаправление увело бы запрос на сайт, которого пользователь не видел.
        let agent: Agent = Agent::config_builder()
            .tls_config(tls)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        let wrong = |error: ureq::Error| failed(&site, error);
        let response = match &request.content {
            Some(content) => {
                let mut call = agent.post(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.send(&content[..])
            }
            None => {
                let mut call = agent.get(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.call()
            }
        };
        let mut response = response.map_err(wrong)?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .map_err(wrong)
    }

    fn read_database(&self, request: &DatabaseRequest) -> Result<Table, Fault> {
        let stop = || self.cancel.is_cancelled();
        self.bases.read(request, &stop).map_err(|own| match own {
            Ok(place) => self.ask(Outside::Database(place)),
            Err(fault) => fault,
        })
    }

    fn read_page(&self, data: &[u8]) -> Result<Vec<PageTable>, Fault> {
        Ok(ro_commands::page_tables(data))
    }

    fn select_page(
        &self,
        data: &[u8],
        row: Option<&str>,
        columns: &[&str],
    ) -> Result<Vec<Vec<Option<PageNode>>>, Fault> {
        ro_commands::select_page(data, row, columns)
    }

    fn read_pdf(&self, data: &[u8], request: &PdfRequest) -> Result<Vec<PdfTable>, Fault> {
        ro_commands::pdf_tables(data, request)
    }

    fn open(&self, data: &[u8]) -> Result<Workbook, Fault> {
        match OpenDocument::open(data.to_vec(), &self.options) {
            Ok(OpenDocument::Sheets(opened)) => Ok(opened.session.model().clone()),
            Ok(_) => Err(Fault::format("это не книга", "this is not a workbook")),
            Err(error) => Err(Fault::format(
                error.localize(Language::Russian),
                error.localize(Language::English),
            )),
        }
    }
}

/// Что лежит по адресу или в файле.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Content {
    #[default]
    Page,
    Csv,
    Json,
    Workbook,
    Pdf,
    /// Веб-служба OData.
    Service,
}

impl Content {
    pub const ALL: [Self; 6] = [
        Self::Page,
        Self::Csv,
        Self::Json,
        Self::Workbook,
        Self::Pdf,
        Self::Service,
    ];

    pub fn title(self, language: Language) -> &'static str {
        match self {
            Self::Page => language.pick("таблицу веб-страницы", "a web page table"),
            Self::Csv => "CSV",
            Self::Json => "JSON",
            Self::Workbook => language.pick("книгу Excel", "an Excel workbook"),
            Self::Pdf => language.pick("таблицу PDF", "a PDF table"),
            Self::Service => language.pick("службу OData", "an OData service"),
        }
    }

    /// По расширению имени или адреса.
    fn of(name: &str) -> Option<Self> {
        let (_, kind) = name.rsplit_once('.')?;
        Some(match &*kind.to_lowercase() {
            "csv" | "txt" | "tsv" => Self::Csv,
            "json" => Self::Json,
            "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => Self::Workbook,
            "pdf" => Self::Pdf,
            "htm" | "html" => Self::Page,
            _ => return None,
        })
    }
}

/// Разделитель и кодировка CSV по началу файла.
fn csv_options(start: &[u8]) -> String {
    let line = start.split(|byte| *byte == b'\n').next().unwrap_or(start);
    let count = |sign: u8| line.iter().filter(|byte| **byte == sign).count();
    let (sign, _) = [(b',', ","), (b';', ";"), (b'\t', "#(tab)"), (b'|', "|")]
        .map(|(byte, sign)| (sign, count(byte)))
        .into_iter()
        .rev()
        .max_by_key(|(_, count)| *count)
        .unwrap_or((",", 0));
    // Знак на границе прочитанного куска может быть обрезан.
    let is_utf = match std::str::from_utf8(start) {
        Ok(_) => true,
        Err(error) => error.valid_up_to() + 4 > start.len(),
    };
    let page = if is_utf { 65001 } else { 1251 };
    format!("[Delimiter=\"{sign}\", Encoding={page}]")
}

fn start_of(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut start = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(64 << 10).read_to_end(&mut start))
        .map_err(|error| error.to_string())?;
    Ok(start)
}

/// Запрос над содержимым файла или ответом сайта.
fn steps(contents: &str, kind: Content, start: &[u8], language: Language) -> String {
    let source = language.pick("Источник", "Source");
    let header = language.pick("Заголовки", "Headers");
    let promoted = |from: &str| format!("Table.PromoteHeaders({from}, [PromoteAllScalars=true])");
    match kind {
        Content::Json => {
            format!("let\n    {source} = Json.Document({contents})\nin\n    {source}")
        }
        Content::Csv => format!(
            "let\n    {source} = Csv.Document({contents}, {}),\n    {header} = {}\nin\n    {header}",
            csv_options(start),
            promoted(source)
        ),
        Content::Workbook => {
            let sheet = language.pick("Лист", "Sheet");
            format!(
                "let\n    {source} = Excel.Workbook({contents}),\n    {sheet} = {source}{{0}}[Data],\n    {header} = {}\nin\n    {header}",
                promoted(sheet)
            )
        }
        Content::Pdf => {
            // Без таблиц остаётся текст первой страницы.
            let (found, table) = language.pick(("Таблицы", "Таблица"), ("Tables", "Table"));
            format!(
                "let\n    {source} = Pdf.Tables({contents}),\n    {found} = Table.SelectRows({source}, each [Kind] = \"Table\"),\n    {table} = if Table.IsEmpty({found}) then {source}{{0}}[Data] else {found}{{0}}[Data],\n    {header} = {}\nin\n    {header}",
                promoted(table)
            )
        }
        Content::Service => {
            // По корню службы приходит список таблиц, берётся первая.
            let table = language.pick("Таблица", "Table");
            let feed = contents.replacen("Web.Contents", "OData.Feed", 1);
            format!(
                "let\n    {source} = {feed},\n    {table} = if {source} is table and Table.HasColumns({source}, {{\"Name\", \"Data\", \"Signature\"}}) then {source}{{0}}[Data] else {source}\nin\n    {table}"
            )
        }
        Content::Page => {
            let table = language.pick("Таблица", "Table");
            format!(
                "let\n    {source} = Web.Page({contents}),\n    {table} = {source}{{0}}[Data]\nin\n    {table}"
            )
        }
    }
}

/// Имя запроса из имени файла, папки или сайта.
fn title(name: &str) -> String {
    let clean = |letter| match letter {
        '"' | '.' | '/' | '\\' | ':' => '_',
        letter => letter,
    };
    name.chars().map(clean).take(60).collect()
}

fn literal(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Запрос, который читает выбранный файл.
pub(super) fn query_over(path: &Path, language: Language) -> Result<(String, String), String> {
    let kind = Content::of(&path.to_string_lossy()).unwrap_or(Content::Workbook);
    let start = match kind {
        Content::Csv => start_of(path)?,
        _ => Vec::new(),
    };
    let contents = format!("File.Contents({})", literal(&path.to_string_lossy()));
    let name = title(&path.file_stem().unwrap_or_default().to_string_lossy());
    Ok((name, steps(&contents, kind, &start, language)))
}

/// Запрос, который складывает все файлы папки в одну таблицу. Берутся файлы
/// того вида, которого в папке больше. Имя файла попадает в последний столбец.
pub(super) fn query_over_folder(
    folder: &Path,
    language: Language,
) -> Result<(String, String), String> {
    let files = fs::read_dir(folder).map_err(|error| error.to_string())?;
    let mut paths: Vec<PathBuf> = files.flatten().map(|own| own.path()).collect();
    paths.sort();
    let mut kinds: Vec<(String, usize, PathBuf)> = Vec::new();
    for path in paths.into_iter().filter(|own| own.is_file()) {
        let name = path.to_string_lossy();
        if !matches!(Content::of(&name), Some(Content::Csv | Content::Workbook)) {
            continue;
        }
        let kind = path.extension().unwrap_or_default().to_string_lossy();
        let kind = format!(".{}", kind.to_lowercase());
        match kinds.iter_mut().find(|own| own.0 == kind) {
            Some(own) => own.1 += 1,
            None => kinds.push((kind, 1, path)),
        }
    }
    let most = kinds.into_iter().rev().max_by_key(|own| own.1);
    let Some((extension, _, first)) = most else {
        return Err(language
            .pick(
                "в папке нет файлов CSV, TXT, TSV и книг",
                "the folder has no CSV, TXT, TSV files or workbooks",
            )
            .to_owned());
    };
    let (source, files, file, tables, rows, column) = language.pick(
        ("Источник", "Файлы", "файл", "Таблицы", "Строки", "Файл"),
        ("Source", "Files", "file", "Tables", "Rows", "File"),
    );
    let content = format!("{file}[Content]");
    let data = match Content::of(&extension) {
        Some(Content::Csv) => {
            format!(
                "Csv.Document({content}, {})",
                csv_options(&start_of(&first)?)
            )
        }
        _ => format!("Excel.Workbook({content}){{0}}[Data]"),
    };
    let text = format!(
        "let\n    {source} = Folder.Files({}),\n    \
         {files} = Table.SelectRows({source}, each Text.Lower([Extension]) = {}),\n    \
         {tables} = List.Transform(Table.ToRecords({files}), ({file}) => Table.AddColumn(\
         Table.PromoteHeaders({data}, [PromoteAllScalars=true]), \"{column}\", each {file}[Name], type text)),\n    \
         {rows} = Table.Combine({tables})\nin\n    {rows}",
        literal(&folder.to_string_lossy()),
        literal(&extension)
    );
    let name = title(&folder.file_name().unwrap_or_default().to_string_lossy());
    Ok((name, text))
}

/// Адрес нового запроса.
#[derive(Default)]
pub(super) struct Address {
    pub is_open: bool,
    url: String,
    kind: Content,
    /// Адрес, по которому вид уже угадан.
    guessed: String,
}

impl Address {
    /// Поля нового запроса. Возвращает его имя и текст.
    pub fn show(&mut self, ui: &mut Ui, language: Language) -> Option<(String, String)> {
        let label = ui.label(language.pick("Адрес в интернете", "Web address"));
        ui.add(
            TextEdit::singleline(&mut self.url)
                .hint_text("https://")
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id);
        let url = self.url.trim().to_owned();
        if url != self.guessed {
            let path = url.split(['?', '#']).next().unwrap_or_default();
            // Без пути точка относится к имени сайта: example.com.
            let path = path.split_once("://").map_or("", |(_, rest)| rest);
            let path = path.split_once('/').map_or("", |(_, path)| path);
            self.kind = Content::of(path).unwrap_or_default();
            self.guessed.clone_from(&url);
        }
        let label = ui.label(language.pick("Прочитать как", "Read as"));
        ComboBox::from_id_salt("web content")
            .selected_text(self.kind.title(language))
            .show_ui(ui, |ui| {
                for kind in Content::ALL {
                    ui.selectable_value(&mut self.kind, kind, kind.title(language));
                }
            })
            .response
            .labelled_by(label.id);
        let site = site(&url);
        let title = language.pick("Создать запрос к сайту", "Create a web query");
        let button = ui.add_enabled(site.is_some(), Button::new(title));
        let site = site.filter(|_| button.clicked())?;
        self.is_open = false;
        let contents = format!("Web.Contents({})", literal(&url));
        // Начало ответа ещё неизвестно: CSV читается с запятой и UTF-8.
        let text = steps(&contents, self.kind, b"", language);
        let name = site.split_once("://").map_or("", |(_, host)| host);
        Some((title_of_site(name), text))
    }
}

fn title_of_site(host: &str) -> String {
    title(host.strip_prefix("www.").unwrap_or(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_read_without_tricks() {
        assert_eq!(
            site("HTTPS://Example.com:8443/a?b=c").as_deref(),
            Some("https://example.com:8443")
        );
        for wrong in [
            "https://good.com@evil.com/",
            "file:///etc/passwd",
            "ftp://x",
            "https://",
            "plain",
        ] {
            assert_eq!(site(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn closed_sources_are_remembered_and_not_read() {
        let access = Access {
            allowed: vec![Outside::Site("https://a.test".to_owned())],
            asked: Mutex::default(),
            options: OpenOptions::default(),
            cancel: Cancel::new(),
            bases: Bases::default(),
        };
        assert!(access.read_file("/etc/hostname").is_err());
        assert!(access.read_file("/etc/hostname").is_err());
        let request = WebRequest {
            url: "https://b.test/x".to_owned(),
            ..WebRequest::default()
        };
        assert!(access.fetch(&request).is_err());
        let asked = access.asked.into_inner().unwrap();
        assert_eq!(
            asked,
            [
                Outside::File("/etc/hostname".into()),
                Outside::Site("https://b.test".to_owned())
            ]
        );
    }

    #[test]
    fn a_folder_becomes_one_query() {
        let folder = std::env::temp_dir().join(format!("ro-folder-query-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert!(query_over_folder(&folder, Language::English).is_err());
        fs::write(folder.join("a.csv"), "City;Sum\nOmsk;1\n").unwrap();
        fs::write(folder.join("b.CSV"), "City;Sum\nTver;2\n").unwrap();
        fs::write(folder.join("note.xlsx"), "").unwrap();
        let (name, text) = query_over_folder(&folder, Language::English).unwrap();
        assert!(name.starts_with("ro-folder-query"));
        assert!(text.contains("= \".csv\"") && text.contains("[Delimiter=\";\", Encoding=65001]"));
        let access = Access {
            allowed: vec![Outside::Folder(folder.clone())],
            asked: Mutex::default(),
            options: OpenOptions::default(),
            cancel: Cancel::new(),
            bases: Bases::default(),
        };
        let book = Workbook::with_sheet("S").unwrap();
        let run = book
            .try_query("Q", &text, None, &access, &|| false)
            .unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(run.grid.columns, ["City", "Sum", "File"]);
        let cells: Vec<String> = run
            .grid
            .rows
            .iter()
            .map(|row| format!("{:?}", row.iter().map(|own| &own.0).collect::<Vec<_>>()))
            .collect();
        assert_eq!(cells.len(), 2);
        assert!(cells[1].contains("Tver") && cells[1].contains("b.CSV"));
    }

    #[test]
    fn a_web_page_table_is_read_after_consent() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let place = format!("http://{}", server.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let page = "<table><tr><th>Код<th>Курс</tr><tr><td>USD<td>80</table>";
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                page.len()
            );
            stream.write_all((head + page).as_bytes()).unwrap();
        });
        let contents = format!("Web.Contents({})", literal(&format!("{place}/rates")));
        let text = steps(&contents, Content::Page, b"", Language::Russian);
        let access = |allowed| Access {
            allowed,
            asked: Mutex::default(),
            options: OpenOptions::default(),
            cancel: Cancel::new(),
            bases: Bases::default(),
        };
        let book = Workbook::with_sheet("S").unwrap();
        let closed = access(Vec::new());
        assert!(
            book.try_query("Q", &text, None, &closed, &|| false)
                .is_err()
        );
        let asked = closed.asked.into_inner().unwrap();
        assert_eq!(asked, [Outside::Site(place)]);
        let run = book
            .try_query("Q", &text, None, &access(asked), &|| false)
            .unwrap();
        served.join().unwrap();
        assert_eq!(run.grid.columns, ["Код", "Курс"]);
        assert_eq!(run.grid.rows[0][0].0, ro_calc::Value::text("USD"));
    }

    #[test]
    fn page_elements_are_chosen_by_selectors() {
        let access = Access {
            allowed: Vec::new(),
            asked: Mutex::default(),
            options: OpenOptions::default(),
            cancel: Cancel::new(),
            bases: Bases::default(),
        };
        let book = Workbook::with_sheet("S").unwrap();
        // В тексте страницы объявлена чужая кодировка, буквы от неё не портятся.
        let page = "<meta charset=windows-1251><a href='/1'>Чай</a><i>5</i><a>Сок</a>";
        let run = |columns: &str| {
            let text = format!("Html.Table(\"{page}\", {columns}, [RowSelector=\"a\"])");
            book.try_query("Q", &text, None, &access, &|| false)
        };
        let made = run(
            "{{\"Имя\", \"a\"}, {\"Цена\", \"i\"}, {\"Адрес\", \"a\", each [Attributes][href]?}}",
        );
        let made = made.unwrap();
        assert_eq!(made.grid.columns, ["Имя", "Цена", "Адрес"]);
        let text = |row: usize, at: usize| made.grid.rows[row][at].0.clone();
        assert_eq!(text(0, 0), ro_calc::Value::text("Чай"));
        assert_eq!(text(0, 1), ro_calc::Value::text("5"));
        assert_eq!(text(0, 2), ro_calc::Value::text("/1"));
        assert_eq!(text(1, 1), ro_calc::Value::Blank);
        assert!(run("{{\"Имя\", \"a:hover\"}}").is_err());
    }

    #[test]
    fn a_pdf_table_becomes_a_query() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/formats/pdf/tests/samples/tables.pdf"
        );
        let path = PathBuf::from(path);
        let (name, text) = query_over(&path, Language::Russian).unwrap();
        assert_eq!(name, "tables");
        let access = Access {
            allowed: vec![Outside::File(path)],
            asked: Mutex::default(),
            options: OpenOptions::default(),
            cancel: Cancel::new(),
            bases: Bases::default(),
        };
        let book = Workbook::with_sheet("S").unwrap();
        let run = |text: &str| {
            book.try_query("Q", text, None, &access, &|| false)
                .unwrap()
                .grid
        };
        assert_eq!(run(&text).columns, ["Item", "Price", "Column3"]);
        let source = text.lines().nth(1).unwrap().trim().trim_end_matches(',');
        let (_, source) = source.split_once('=').unwrap();
        let names = run(&format!("Table.FromList({source}[Name], each {{_}})"));
        let names: Vec<String> = names
            .rows
            .iter()
            .map(|row| format!("{:?}", row[0].0))
            .collect();
        assert_eq!(names.len(), 5);
        assert!(names[3].contains("Table002 (Page 2-3)"), "{names:?}");
    }

    #[test]
    fn every_kind_of_content_becomes_a_valid_query() {
        for kind in Content::ALL {
            for language in Language::ALL {
                let text = steps("Web.Contents(\"https://a.test/x\")", kind, b"", language);
                assert!(ro_mashup::Document::steps(&text).is_ok(), "{text}");
            }
        }
        assert_eq!(Content::of("data/rates.CSV"), Some(Content::Csv));
        assert_eq!(Content::of("page"), None);
    }
}
