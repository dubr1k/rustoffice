//! Источники и двоичные данные: книга, файлы, сеть, CSV, JSON, строки.

use std::sync::Arc;

use ro_codecs::charset;

use super::{Arguments, Row, json, option, pairs_of, tables, wrong_type};
use crate::eval::{Eval, contained};
use crate::fault::Fault;
use crate::host::{FileEntry, PdfRequest, WebRequest};
use crate::table::{Names, Table};
use crate::value::{Cell, Record, Value};

/// Больше столбцов в CSV не бывает и в Excel.
const MAX_COLUMNS: usize = 16_384;

pub(super) const TABLE: &[Row] = &[
    ("Csv.Document", 1, 5, csv),
    ("Excel.CurrentWorkbook", 0, 0, |e, _| {
        let rows = e
            .host
            .current_workbook()?
            .into_iter()
            .map(|item| Arc::from([Ok(Value::Table(item.content)), Ok(Value::text(item.name))]))
            .collect();
        named(&["Content", "Name"], rows)
    }),
    ("Excel.Workbook", 1, 3, |e, a| {
        let promote = match a.at(1) {
            Value::Logical(value) => *value,
            options => matches!(option(options, "UseHeaders")?, Some(Value::Logical(true))),
        };
        let mut rows = Vec::new();
        for item in e.host.open_workbook(a.binary(0)?)? {
            let mut data = Value::Table(item.data);
            if promote && item.kind != "Table" {
                let function = super::find("Table.PromoteHeaders");
                data = e.call(&function.unwrap_or_default(), &[data])?;
            }
            rows.push(Arc::from([
                Ok(Value::text(&item.name)),
                Ok(data),
                Ok(Value::text(&item.name)),
                Ok(Value::text(item.kind)),
                Ok(Value::Logical(item.is_hidden)),
            ]));
        }
        named(&["Name", "Data", "Item", "Kind", "Hidden"], rows)
    }),
    ("File.Contents", 1, 2, |e, a| {
        let data = e.host.read_file(a.text(0)?)?;
        Ok(Value::Binary(data.into()))
    }),
    ("Folder.Contents", 1, 2, |e, a| {
        files(e.host.read_folder(a.text(0)?, false)?)
    }),
    ("Folder.Files", 1, 2, |e, a| {
        files(e.host.read_folder(a.text(0)?, true)?)
    }),
    ("Html.Table", 2, 3, html),
    ("Json.Document", 1, 2, |_, a| {
        json::parse(&decoded(a.at(0), a.at(1))?)
    }),
    ("Json.FromValue", 1, 2, |_, a| {
        let mut output = String::new();
        json::write(a.at(0), &mut output)?;
        Ok(Value::Binary(output.into_bytes().into()))
    }),
    ("Lines.FromBinary", 1, 4, |_, a| {
        Ok(lines(&decoded(a.at(0), a.at(3))?))
    }),
    ("Lines.FromText", 1, 3, |_, a| Ok(lines(a.text(0)?))),
    ("Lines.ToBinary", 1, 4, |_, a| {
        Ok(Value::Binary(united(a)?.into_bytes().into()))
    }),
    ("Lines.ToText", 1, 2, |_, a| united(a).map(Value::text)),
    ("Pdf.Tables", 1, 2, pdf),
    ("Text.FromBinary", 1, 2, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        decoded(a.at(0), a.at(1)).map(Value::text)
    }),
    ("Text.ToBinary", 1, 3, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let text = a.text(0)?;
        let mark = a.flag(2, false)?;
        let wide = |order: fn(u16) -> [u8; 2]| {
            let units = mark
                .then_some(0xFEFF)
                .into_iter()
                .chain(text.encode_utf16());
            units.flat_map(order).collect::<Vec<u8>>()
        };
        let bytes = match a.number_or(1, 65001.0)? as u32 {
            65001 | 20127 => {
                let mut bytes = Vec::new();
                if mark {
                    bytes.extend("\u{feff}".bytes());
                }
                bytes.extend(text.bytes());
                bytes
            }
            1200 => wide(u16::to_le_bytes),
            1201 => wide(u16::to_be_bytes),
            page => return Err(unknown_page(page)),
        };
        Ok(Value::Binary(bytes.into()))
    }),
    ("Web.Contents", 1, 2, |e, a| {
        let options = a.at(1);
        let mut request = WebRequest {
            url: a.text(0)?.to_string(),
            ..WebRequest::default()
        };
        if let Some(Value::Text(path)) = option(options, "RelativePath")? {
            request.url = format!(
                "{}/{}",
                request.url.trim_end_matches('/'),
                path.trim_start_matches('/')
            );
        }
        if let Some(query @ Value::Record(_)) = option(options, "Query")? {
            let build = super::find("Uri.BuildQueryString").unwrap_or_default();
            if let Value::Text(text) = e.call(&build, std::slice::from_ref(query))? {
                let sign = if request.url.contains('?') { '&' } else { '?' };
                request.url.push(sign);
                request.url.push_str(&text);
            }
        }
        if let Some(Value::Record(headers)) = option(options, "Headers")? {
            for (name, cell) in headers.fields() {
                let text = super::convert::to_text(&cell.clone()?, e.culture)?;
                request.headers.push((name.to_string(), text));
            }
        }
        if let Some(Value::Binary(content)) = option(options, "Content")? {
            request.content = Some(content.to_vec());
        }
        Ok(Value::Binary(e.host.fetch(&request)?.into()))
    }),
    ("Web.Page", 1, 1, |e, a| {
        let data = page_bytes(a.at(0))?;
        let pages = e.host.read_page(&data)?;
        let mut rows = Vec::with_capacity(pages.len());
        for own in pages {
            let text = |own: &str| match own {
                "" => Ok(Value::Null),
                own => Ok(Value::text(own)),
            };
            rows.push(Arc::from([
                text(&own.caption),
                Ok(Value::text("Table")),
                text(&own.class),
                text(&own.id),
                page_table(e, own.rows, own.has_header),
            ]));
        }
        named(&["Caption", "Source", "ClassName", "Id", "Data"], rows)
    }),
];

pub(super) fn named(names: &[&str], rows: Vec<Arc<[Cell]>>) -> Cell {
    let names = Names::new(names.iter().map(|own| Arc::from(*own)).collect())?;
    Ok(Value::Table(Table::new(names, rows)))
}

/// Страница байтами. У текста кодировка уже известна, что бы ни говорила сама
/// страница.
fn page_bytes(value: &Value) -> Result<Arc<[u8]>, Fault> {
    match value {
        Value::Text(text) => Ok(format!("\u{feff}{text}").into_bytes().into()),
        Value::Binary(bytes) => Ok(bytes.clone()),
        other => Err(wrong_type(other, "binary")),
    }
}

/// Таблица из элементов страницы: столбцы заданы селекторами CSS, третья часть
/// столбца — функция над записью с текстом и атрибутами элемента.
fn html(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let data = page_bytes(a.at(0))?;
    let columns = pairs_of(a.at(1))?;
    let (mut names, mut selectors) = (Vec::new(), Vec::new());
    for column in &columns {
        names.push(column.text(0)?.clone());
        selectors.push(&**column.text(1)?);
    }
    let row = match option(a.at(2), "RowSelector")? {
        Some(Value::Text(row)) => Some(&**row),
        _ => None,
    };
    let found = eval.host.select_page(&data, row, &selectors)?;
    eval.spend(found.len() * columns.len())?;
    let mut rows = Vec::with_capacity(found.len());
    for line in found {
        let mut cells = Vec::with_capacity(columns.len());
        for (own, column) in line.into_iter().zip(&columns) {
            cells.push(match own {
                None => Ok(Value::Null),
                Some(own) if column.has(2) => {
                    let attributes = own.attributes.into_iter();
                    let attributes =
                        attributes.map(|(name, value)| (name.into(), Ok(Value::text(value))));
                    let attributes = Record::new(attributes.collect())?;
                    let record = Record::new(vec![
                        ("TextContent".into(), Ok(Value::text(own.text))),
                        ("Attributes".into(), Ok(Value::Record(attributes))),
                    ])?;
                    contained(eval.call(column.function(2)?, &[Value::Record(record)]))?
                }
                Some(own) => Ok(Value::text(own.text)),
            });
        }
        rows.push(cells.into());
    }
    Ok(Value::Table(Table::new(Names::new(names)?, rows)))
}

/// Таблицы файла PDF: `Page001` — весь текст страницы, `Table001` — таблица.
fn pdf(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let options = a.at(1);
    let page = |name: &str| -> Result<Option<usize>, Fault> {
        option(options, name)?
            .map(|own| std::slice::from_ref(own).count(0))
            .transpose()
    };
    let flag = |name: &str, other: bool| -> Result<bool, Fault> {
        option(options, name)?.map_or(Ok(other), crate::eval::logical)
    };
    let request = PdfRequest {
        first: page("StartPage")?.unwrap_or(1).saturating_sub(1),
        last: page("EndPage")?.unwrap_or(usize::MAX),
        joins_pages: flag("MultiPageTables", true)?,
        needs_borders: flag("EnforceBorderLines", false)?,
    };
    let (mut pages, mut tables) = (0, 0);
    let mut rows = Vec::new();
    for own in eval.host.read_pdf(a.binary(0)?, &request)? {
        let width = own.rows.first().map_or(0, Vec::len);
        eval.spend(own.rows.len() * width)?;
        let (kind, count) = match own.is_page {
            true => ("Page", &mut pages),
            false => ("Table", &mut tables),
        };
        *count += 1;
        let id = format!("{kind}{count:03}");
        let name = match (own.is_page, own.first == own.last) {
            (true, _) => id.clone(),
            (false, true) => format!("{id} (Page {})", own.first + 1),
            (false, false) => format!("{id} (Page {}-{})", own.first + 1, own.last + 1),
        };
        rows.push(Arc::from([
            Ok(Value::text(id)),
            Ok(Value::text(name)),
            Ok(Value::text(kind)),
            page_table(eval, own.rows, false),
        ]));
    }
    named(&["Id", "Name", "Kind", "Data"], rows)
}

/// Таблица страницы. Повторные и пустые заголовки получают номер.
fn page_table(eval: &mut Eval<'_>, mut rows: Vec<Vec<String>>, has_header: bool) -> Cell {
    let width = rows.first().map_or(0, Vec::len);
    eval.spend(rows.len() * width)?;
    let names = if has_header {
        let mut used = std::collections::HashSet::new();
        let titles = rows.remove(0).into_iter().enumerate();
        let titles = titles.map(|(at, title)| {
            let base = match title.is_empty() {
                true => format!("Column{}", at + 1),
                false => title,
            };
            let mut all = std::iter::once(base.clone())
                .chain((1..).map(|number: u32| format!("{base}_{number}")));
            let name = all.find(|name| used.insert(name.clone()));
            Arc::from(name.unwrap_or(base))
        });
        Names::new(titles.collect())?
    } else {
        Names::numbered(width)
    };
    let text = |own: String| match own.is_empty() {
        true => Ok(Value::Null),
        false => Ok(Value::text(own)),
    };
    let rows = rows.into_iter();
    let rows = rows.map(|row| row.into_iter().map(text).collect());
    Ok(Value::Table(Table::new(names, rows.collect())))
}

fn files(entries: Vec<FileEntry>) -> Cell {
    let moment = |ticks: Option<i64>| Ok(ticks.map_or(Value::Null, Value::DateTime));
    let rows = entries
        .into_iter()
        .map(|entry| {
            let extension = entry
                .name
                .rfind('.')
                .map_or(String::new(), |at| entry.name[at..].to_owned());
            Arc::from([
                Ok(entry
                    .content
                    .map_or(Value::Null, |own| Value::Binary(own.into()))),
                Ok(Value::text(&entry.name)),
                Ok(Value::text(extension)),
                moment(entry.created),
                moment(entry.modified),
                Ok(Value::text(&entry.folder)),
            ])
        })
        .collect();
    named(
        &[
            "Content",
            "Name",
            "Extension",
            "Date created",
            "Date modified",
            "Folder Path",
        ],
        rows,
    )
}

fn unknown_page(page: u32) -> Fault {
    Fault::expression(
        format!("кодировка {page} не поддерживается"),
        format!("the encoding {page} is not supported"),
    )
}

/// Текст из двоичных данных. Без явной кодировки её определяет начало файла.
pub(super) fn decoded(value: &Value, encoding: &Value) -> Result<String, Fault> {
    let bytes = match value {
        Value::Text(text) => return Ok(text.to_string()),
        Value::Binary(bytes) => bytes,
        other => return Err(wrong_type(other, "binary")),
    };
    let wide = |order: fn([u8; 2]) -> u16, skip: usize| {
        let units: Vec<u16> = bytes[skip..]
            .chunks_exact(2)
            .map(|pair| order([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes[..] {
        [0xFF, 0xFE, ..] => return Ok(wide(u16::from_le_bytes, 2)),
        [0xFE, 0xFF, ..] => return Ok(wide(u16::from_be_bytes, 2)),
        [0xEF, 0xBB, 0xBF, ..] => {
            return Ok(String::from_utf8_lossy(&bytes[3..]).into_owned());
        }
        _ => {}
    }
    let page = match encoding {
        Value::Number(page) => *page as u32,
        _ => 65001,
    };
    match page {
        1200 => Ok(wide(u16::from_le_bytes, 0)),
        1201 => Ok(wide(u16::from_be_bytes, 0)),
        65001 | 20127 => Ok(String::from_utf8_lossy(bytes).into_owned()),
        page => code_page(bytes, page).ok_or_else(|| unknown_page(page)),
    }
}

fn code_page(bytes: &[u8], page: u32) -> Option<String> {
    let charset = charset::Charset::by_code_page(page)?;
    Some(charset.decode(bytes).0.into_owned())
}

fn lines(text: &str) -> Value {
    Value::list(text.lines().map(Value::text))
}

fn united(a: &[Value]) -> Result<String, Fault> {
    let separator = if a.has(1) {
        a.text(1)?.to_string()
    } else {
        "\r\n".to_owned()
    };
    let mut output = String::new();
    for name in a.names(0)? {
        output.push_str(&name);
        output.push_str(&separator);
    }
    Ok(output)
}

/// Второй аргумент — запись параметров либо число или список столбцов.
fn csv(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    let options = a.at(1);
    let is_record = matches!(options, Value::Record(_));
    let given = |name: &str, at: usize| -> Result<Value, Fault> {
        if is_record {
            Ok(option(options, name)?.cloned().unwrap_or_default())
        } else {
            Ok(a.at(at).clone())
        }
    };
    let columns = given("Columns", 1)?;
    let text = decoded(a.at(0), &given("Encoding", 4)?)?;
    let delimiter = match given("Delimiter", 2)? {
        Value::Text(sign) => sign.chars().next().unwrap_or(','),
        _ => ',',
    };
    // QuoteStyle.None: перевод строки всегда заканчивает запись.
    let multiline = !matches!(given("QuoteStyle", 9)?, Value::Number(style) if style == 0.0);
    let mut rows = split(&text, delimiter, multiline);
    let most = rows.iter().map(Vec::len).max().unwrap_or(0);
    if most > MAX_COLUMNS {
        return Err(Fault::format(
            "в строке слишком много столбцов",
            "too many columns in a line",
        ));
    }
    let (names, kinds) = tables::schema(&columns, most)?;
    eval.spend(rows.len() * names.len())?;
    let rows = rows
        .drain(..)
        .map(|mut row| {
            row.resize(names.len(), String::new());
            row.into_iter().map(|own| Ok(Value::text(own))).collect()
        })
        .collect();
    Ok(Value::Table(Table::typed(names, kinds, rows)))
}

fn split(text: &str, delimiter: char, multiline: bool) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let (mut in_quotes, mut is_started) = (false, false);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if in_quotes && (multiline || !matches!(letter, '\r' | '\n')) {
            if letter != '"' {
                field.push(letter);
            } else if letters.next_if_eq(&'"').is_some() {
                field.push('"');
            } else {
                in_quotes = false;
            }
            continue;
        }
        in_quotes = false;
        is_started = true;
        match letter {
            '"' if field.is_empty() => in_quotes = true,
            '\r' | '\n' => {
                if letter == '\r' {
                    letters.next_if_eq(&'\n');
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                is_started = false;
            }
            _ if letter == delimiter => row.push(std::mem::take(&mut field)),
            _ => field.push(letter),
        }
    }
    if is_started || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}
