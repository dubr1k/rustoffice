//! Что видит запрос: таблицы и имена книги, а через [`QueryAccess`] — файлы,
//! сеть и другие книги, если вызывающая сторона их разрешила.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ro_calc::{CellKey, ErrorKind, Range, SheetId, Value};
use ro_mashup::{
    CurrentItem, DatabaseRequest, EXCEL_EPOCH, Fault, FileEntry, Host, Names, PageNode, PageTable,
    PdfRequest, PdfTable, SheetItem, TICKS_PER_DAY, Table, Value as QueryValue, WebRequest,
};

use crate::{SheetVisibility, Workbook};

/// Источники за пределами книги. По умолчанию закрыты.
pub trait QueryAccess: Sync {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        Err(denied(path))
    }

    fn read_folder(&self, path: &str, is_deep: bool) -> Result<Vec<FileEntry>, Fault> {
        let _ = is_deep;
        Err(denied(path))
    }

    fn fetch(&self, request: &WebRequest) -> Result<Vec<u8>, Fault> {
        Err(denied(&request.url))
    }

    /// К базе подключается только окно: там пользователь видит адрес сервера и
    /// сам вводит пароль.
    fn read_database(&self, request: &DatabaseRequest) -> Result<Table, Fault> {
        let place = format!("{}/{}", request.server, request.database);
        Err(Fault::source(
            format!("базу данных запрос читает только в окне RustOffice: {place}"),
            format!("a query reads a database only in the RustOffice window: {place}"),
        ))
    }

    /// Таблицы прочитанной веб-страницы.
    fn read_page(&self, data: &[u8]) -> Result<Vec<PageTable>, Fault> {
        let _ = data;
        Err(denied("Web.Page"))
    }

    /// Элементы страницы по селекторам CSS.
    fn select_page(
        &self,
        data: &[u8],
        row: Option<&str>,
        columns: &[&str],
    ) -> Result<Vec<Vec<Option<PageNode>>>, Fault> {
        let _ = (data, row, columns);
        Err(denied("Html.Table"))
    }

    fn read_pdf(&self, data: &[u8], request: &PdfRequest) -> Result<Vec<PdfTable>, Fault> {
        let _ = (data, request);
        Err(denied("Pdf.Tables"))
    }

    /// Открывает книгу, прочитанную из файла или сети.
    fn open(&self, data: &[u8]) -> Result<Workbook, Fault> {
        let _ = data;
        Err(denied("Excel.Workbook"))
    }
}

/// Запросу доступна только сама книга.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAccess;

impl QueryAccess for NoAccess {}

fn denied(what: &str) -> Fault {
    Fault::source(
        format!("доступ к источнику не разрешён: {what}"),
        format!("access to the source is not allowed: {what}"),
    )
}

pub(super) struct BookHost<'a> {
    pub book: &'a Workbook,
    pub access: &'a dyn QueryAccess,
    /// Состояние простого генератора для `Number.Random`.
    pub random: AtomicU64,
}

impl<'a> BookHost<'a> {
    pub fn new(book: &'a Workbook, access: &'a dyn QueryAccess) -> Self {
        let seed = book.book.environment.now.to_bits() | 1;
        Self {
            book,
            access,
            random: AtomicU64::new(seed),
        }
    }
}

impl Host for BookHost<'_> {
    fn current_workbook(&self) -> Result<Vec<CurrentItem>, Fault> {
        let mut output = Vec::new();
        for table in self.book.book.tables() {
            let names = table.columns.iter().map(|own| own.name.as_str().into());
            output.push(CurrentItem {
                name: table.name.clone(),
                content: read(self.book, table.sheet, table.data(), Some(names.collect()))?,
            });
        }
        for name in self.book.book.names() {
            if let Some((sheet, range)) = named_range(self.book, &name.source, name.scope) {
                output.push(CurrentItem {
                    name: name.name.clone(),
                    content: read(self.book, sheet, range, None)?,
                });
            }
        }
        Ok(output)
    }

    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        self.access.read_file(path)
    }

    fn read_folder(&self, path: &str, is_deep: bool) -> Result<Vec<FileEntry>, Fault> {
        self.access.read_folder(path, is_deep)
    }

    fn fetch(&self, request: &WebRequest) -> Result<Vec<u8>, Fault> {
        self.access.fetch(request)
    }

    fn read_database(&self, request: &DatabaseRequest) -> Result<Table, Fault> {
        self.access.read_database(request)
    }

    fn read_page(&self, data: &[u8]) -> Result<Vec<PageTable>, Fault> {
        self.access.read_page(data)
    }

    fn select_page(
        &self,
        data: &[u8],
        row: Option<&str>,
        columns: &[&str],
    ) -> Result<Vec<Vec<Option<PageNode>>>, Fault> {
        self.access.select_page(data, row, columns)
    }

    fn read_pdf(&self, data: &[u8], request: &PdfRequest) -> Result<Vec<PdfTable>, Fault> {
        self.access.read_pdf(data, request)
    }

    fn open_workbook(&self, data: &[u8]) -> Result<Vec<SheetItem>, Fault> {
        let other = self.access.open(data)?;
        let mut output = Vec::new();
        for layout in &other.layouts {
            let Some(sheet) = other.book.sheet(layout.id) else {
                continue;
            };
            let data = match used(&other, layout.id) {
                Some(range) => read(&other, layout.id, range, None)?,
                None => Table::new(Names::numbered(0), Vec::new()),
            };
            output.push(SheetItem {
                name: sheet.name.clone(),
                kind: "Sheet",
                is_hidden: layout.visibility != SheetVisibility::Visible,
                data,
            });
        }
        for table in other.book.tables() {
            let names = table.columns.iter().map(|own| own.name.as_str().into());
            output.push(SheetItem {
                name: table.name.clone(),
                kind: "Table",
                is_hidden: false,
                data: read(&other, table.sheet, table.data(), Some(names.collect()))?,
            });
        }
        Ok(output)
    }

    fn now(&self) -> (i64, i32) {
        let serial = self.book.book.environment.now + f64::from(EXCEL_EPOCH);
        ((serial * TICKS_PER_DAY as f64) as i64, 0)
    }

    fn random(&self) -> f64 {
        let next = |old: u64| {
            let mut state = old;
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let old = self
            .random
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |own| Some(next(own)))
            .unwrap_or(1);
        (next(old) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Область именованного диапазона, если имя указывает на ячейки.
pub(super) fn named_range(
    book: &Workbook,
    source: &str,
    scope: Option<SheetId>,
) -> Option<(SheetId, Range)> {
    let current = scope.or_else(|| book.first_sheet())?;
    book.parse_range(source.trim_start_matches('='), current)
}

/// Прямоугольник от A1 до последней заполненной ячейки.
fn used(book: &Workbook, sheet: SheetId) -> Option<Range> {
    let whole = Range::new(
        ro_calc::Cell::new(0, 0),
        ro_calc::Cell::new(ro_calc::MAX_ROWS - 1, ro_calc::MAX_COLUMNS - 1),
    );
    let keys = book.occupied(sheet, whole);
    let mut cells = keys.iter().map(|key| key.cell);
    let first = cells.next()?;
    let (mut start, mut end) = (first, first);
    for cell in cells {
        start.row = start.row.min(cell.row);
        start.column = start.column.min(cell.column);
        end.row = end.row.max(cell.row);
        end.column = end.column.max(cell.column);
    }
    Some(Range::new(start, end))
}

/// Ячейки диапазона значениями M. Без имён столбцы называются `Column1`.
pub(super) fn read(
    book: &Workbook,
    sheet: SheetId,
    range: Range,
    names: Option<Vec<Arc<str>>>,
) -> Result<Table, Fault> {
    let names = match names {
        Some(names) => Names::new(names)?,
        None => Names::numbered(range.columns() as usize),
    };
    let rows = (range.start.row..=range.end.row)
        .map(|row| {
            (range.start.column..=range.end.column)
                .map(|column| {
                    let key = CellKey::new(sheet, ro_calc::Cell::new(row, column));
                    cell(book, key)
                })
                .collect()
        })
        .collect();
    Ok(Table::new(names, rows))
}

fn cell(book: &Workbook, key: CellKey) -> Result<QueryValue, Fault> {
    Ok(match plain(book, key) {
        Value::Number(number) => {
            if book.format(key).number.is_date() {
                let shift = f64::from(u8::from(book.book.settings.date_1904)) * 1_462.0;
                let ticks = ((number + shift) * TICKS_PER_DAY as f64).round() as i64;
                QueryValue::DateTime(ticks + i64::from(EXCEL_EPOCH) * TICKS_PER_DAY)
            } else {
                QueryValue::Number(number)
            }
        }
        Value::Text(text) => QueryValue::Text(text),
        Value::Bool(value) => QueryValue::Logical(value),
        Value::Error(kind) => {
            return Err(Fault::format(
                format!("в ячейке {} ошибка {kind}", book.address(key)),
                format!("the cell {} contains the error {kind}", book.address(key)),
            ));
        }
        _ => QueryValue::Null,
    })
}

/// Значение ячейки без полей типа данных.
pub(super) fn plain(book: &Workbook, key: CellKey) -> Value {
    match book.book.view(key).value {
        Value::Rich(rich) => rich.plain().clone(),
        Value::Array(array) => array.get(0, 0).clone(),
        Value::Reference(_) | Value::Lambda(_) => Value::Error(ErrorKind::Value),
        other => other,
    }
}

/// Имена таблиц и диапазонов, которые может прочитать запрос.
pub(super) fn readable(book: &Workbook) -> HashSet<String> {
    let tables = book.book.tables().iter().map(|own| own.name.clone());
    let names = book
        .book
        .names()
        .iter()
        .filter(|own| named_range(book, &own.source, own.scope).is_some())
        .map(|own| own.name.clone());
    tables.chain(names).collect()
}
