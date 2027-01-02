use crate::fault::Fault;
use crate::table::Table;

/// Таблица или имя книги для `Excel.CurrentWorkbook()`.
#[derive(Debug, Clone)]
pub struct CurrentItem {
    pub name: String,
    pub content: Table,
}

/// Лист или таблица другой книги для `Excel.Workbook(…)`.
#[derive(Debug, Clone)]
pub struct SheetItem {
    pub name: String,
    /// `Sheet`, `Table` или `DefinedName`.
    pub kind: &'static str,
    pub is_hidden: bool,
    pub data: Table,
}

/// Таблица веб-страницы для `Web.Page(…)`.
#[derive(Debug, Clone, Default)]
pub struct PageTable {
    pub caption: String,
    pub id: String,
    pub class: String,
    /// Строки текста одной ширины.
    pub rows: Vec<Vec<String>>,
    /// Первая строка — заголовки.
    pub has_header: bool,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    /// Папка с разделителем на конце.
    pub folder: String,
    pub content: Option<Vec<u8>>,
    /// Моменты создания и изменения, доли по 100 нс.
    pub created: Option<i64>,
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct WebRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub content: Option<Vec<u8>>,
}

/// Одна выборка из базы данных.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatabaseRequest {
    /// Узел, можно с портом.
    pub server: String,
    pub database: String,
    /// Запрос SQL.
    pub text: String,
    /// Сколько ждать ответа. `None` — обычный предел.
    pub seconds: Option<u64>,
}

/// Элемент веб-страницы: текст и атрибуты.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageNode {
    pub text: String,
    pub attributes: Vec<(String, String)>,
}

/// Какие таблицы файла PDF нужны запросу.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfRequest {
    /// Страницы с нуля, последняя не входит.
    pub first: usize,
    pub last: usize,
    pub joins_pages: bool,
    pub needs_borders: bool,
}

/// Таблица файла PDF или весь текст его страницы.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfTable {
    pub first: usize,
    pub last: usize,
    pub is_page: bool,
    pub rows: Vec<Vec<String>>,
}

/// Всё, что запрос может получить извне. По умолчанию закрыто.
pub trait Host: Sync {
    fn current_workbook(&self) -> Result<Vec<CurrentItem>, Fault> {
        Ok(Vec::new())
    }

    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        Err(denied(path))
    }

    /// Файлы папки. `is_deep` добавляет вложенные.
    fn read_folder(&self, path: &str, is_deep: bool) -> Result<Vec<FileEntry>, Fault> {
        let _ = is_deep;
        Err(denied(path))
    }

    fn fetch(&self, request: &WebRequest) -> Result<Vec<u8>, Fault> {
        Err(denied(&request.url))
    }

    fn read_database(&self, request: &DatabaseRequest) -> Result<Table, Fault> {
        Err(denied(&format!("{}/{}", request.server, request.database)))
    }

    fn open_workbook(&self, data: &[u8]) -> Result<Vec<SheetItem>, Fault> {
        let _ = data;
        Err(Fault::source(
            "чтение других книг здесь недоступно",
            "reading other workbooks is not available here",
        ))
    }

    /// Таблицы веб-страницы. Сценарии страницы не выполняются.
    fn read_page(&self, data: &[u8]) -> Result<Vec<PageTable>, Fault> {
        let _ = data;
        Err(Fault::source(
            "чтение веб-страниц здесь недоступно",
            "reading web pages is not available here",
        ))
    }

    /// Элементы страницы по селекторам CSS: строка на каждый `row`, в ней по
    /// одному элементу на столбец.
    fn select_page(
        &self,
        data: &[u8],
        row: Option<&str>,
        columns: &[&str],
    ) -> Result<Vec<Vec<Option<PageNode>>>, Fault> {
        let _ = (data, row, columns);
        Err(Fault::source(
            "чтение веб-страниц здесь недоступно",
            "reading web pages is not available here",
        ))
    }

    fn read_pdf(&self, data: &[u8], request: &PdfRequest) -> Result<Vec<PdfTable>, Fault> {
        let _ = (data, request);
        Err(Fault::source(
            "чтение PDF здесь недоступно",
            "reading PDF files is not available here",
        ))
    }

    /// Местное время и смещение от UTC в минутах.
    fn now(&self) -> (i64, i32);

    /// Случайное число от 0 до 1.
    fn random(&self) -> f64;
}

fn denied(what: &str) -> Fault {
    Fault::source(
        format!("доступ к источнику не разрешён: {what}"),
        format!("access to the source is not allowed: {what}"),
    )
}

/// Сторона без доступа к данным. Время постоянно, чтобы ответ повторялся.
#[derive(Debug, Clone, Copy, Default)]
pub struct Closed;

impl Host for Closed {
    fn now(&self) -> (i64, i32) {
        (0, 0)
    }

    fn random(&self) -> f64 {
        0.5
    }
}
