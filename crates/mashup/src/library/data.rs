//! Источники и двоичные данные: книга, файлы, сеть, CSV, JSON, строки.

use std::sync::Arc;

use ro_codecs::charset;

use super::{Arguments, Row, json, option, tables, wrong_type};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::host::{FileEntry, WebRequest};
use crate::table::{Names, Table};
use crate::value::{Cell, Value};

/// Больше столбцов в CSV не бывает и в Excel.
const MAX_COLUMNS: usize = 16_384;

pub(super) const TABLE: &[Row] = &[
    ("Binary.Buffer", 1, 1, |_, a| Ok(a.at(0).clone())),
    ("Binary.Combine", 1, 1, |_, a| {
        let mut output = Vec::new();
        for item in super::values_of(a.list(0)?)? {
            match item {
                Value::Binary(bytes) => output.extend_from_slice(&bytes),
                other => return Err(wrong_type(&other, "binary")),
            }
        }
        Ok(Value::Binary(output.into()))
    }),
    ("Binary.FromList", 1, 1, |_, a| {
        let items = super::values_of(a.list(0)?)?;
        let bytes: Result<Vec<u8>, Fault> = (0..items.len())
            .map(|at| items.count(at).map(|own| own as u8))
            .collect();
        Ok(Value::Binary(bytes?.into()))
    }),
    ("Binary.FromText", 1, 2, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let text = a.text(0)?;
        let bytes = if a.number_or(1, 0.0)? == 1.0 {
            (0..text.len() / 2)
                .map(|at| {
                    let pair = text.get(at * 2..at * 2 + 2)?;
                    u8::from_str_radix(pair, 16).ok()
                })
                .collect()
        } else {
            ro_codecs::base64::decode(text)
        };
        bytes
            .map(|own: Vec<u8>| Value::Binary(own.into()))
            .ok_or_else(|| {
                Fault::format(
                    "двоичные данные записаны с ошибкой",
                    "invalid binary encoding",
                )
            })
    }),
    ("Binary.Length", 1, 1, |_, a| {
        Ok(Value::Number(a.binary(0)?.len() as f64))
    }),
    ("Binary.ToList", 1, 1, |_, a| {
        Ok(Value::list(
            a.binary(0)?
                .iter()
                .map(|own| Value::Number(f64::from(*own))),
        ))
    }),
    ("Binary.ToText", 1, 2, |e, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        if a.number_or(1, 0.0)? == 1.0 {
            let digits = a.binary(0)?.iter().map(|own| format!("{own:02x}"));
            return Ok(Value::text(digits.collect::<String>()));
        }
        super::convert::to_text(a.at(0), e.culture).map(Value::text)
    }),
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
        let data = match a.at(0) {
            Value::Text(text) => Arc::from(text.as_bytes()),
            _ => a.binary(0)?.clone(),
        };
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
    ("Xml.Document", 1, 2, |_, a| {
        xml(&decoded(a.at(0), a.at(1))?)
    }),
];

fn named(names: &[&str], rows: Vec<Arc<[Cell]>>) -> Cell {
    let names = Names::new(names.iter().map(|own| Arc::from(*own)).collect())?;
    Ok(Value::Table(Table::new(names, rows)))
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
fn decoded(value: &Value, encoding: &Value) -> Result<String, Fault> {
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

/// Дерево XML в виде вложенных таблиц `Name, Namespace, Value, Attributes`.
fn xml(text: &str) -> Cell {
    use ro_codecs::Limits;
    use ro_codecs::xml::XmlTree;
    let wrong = |_| Fault::format("XML записан с ошибкой", "invalid XML input");
    let tree = XmlTree::parse("xml", text.as_bytes(), &Limits::default()).map_err(wrong)?;
    fn element(tree: &ro_codecs::xml::XmlTree, node: ro_codecs::xml::NodeId) -> Cell {
        let children: Result<Vec<_>, Fault> = tree
            .elements(node)
            .map(|child| match element(tree, child)? {
                Value::List(row) => Ok(row),
                other => Err(wrong_type(&other, "list")),
            })
            .collect();
        let children = children?;
        let names = ["Name", "Namespace", "Value", "Attributes"];
        let value = if children.is_empty() {
            Value::text(tree.text(node))
        } else {
            named(&names, children)?
        };
        let attributes = tree
            .attributes(node)
            .into_iter()
            .map(|own| {
                Arc::from([
                    Ok(Value::text(own.local)),
                    Ok(Value::text(own.namespace)),
                    Ok(Value::text(own.value)),
                ])
            })
            .collect();
        Ok(Value::list([
            Value::text(tree.local_name(node)),
            Value::text(tree.namespace(node)),
            value,
            named(&["Name", "Namespace", "Value"], attributes)?,
        ]))
    }
    match element(&tree, tree.root())? {
        Value::List(row) => named(&["Name", "Namespace", "Value", "Attributes"], vec![row]),
        other => Ok(other),
    }
}
