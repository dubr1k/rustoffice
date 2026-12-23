//! Внешняя книга: листы, имена и сохранённые значения её ячеек.
//!
//! Связи с другими программами (DDE и OLE) не переносятся: на их месте
//! остаётся пустая часть, чтобы номера остальных книг не сдвинулись.

use ro_calc::syntax::quote_sheet;
use ro_calc::{Cell, ErrorKind, Range, column_name};
use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::xml::XmlTree;
use ro_ptg::{error_code, error_of};
use ro_xlsx::text::{decode, encode};

use crate::XlsbError;
use crate::context::Outer;
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::record::{Fields, PutFields, Records, put};
use crate::xml::{Element, Tag, close, number, root};

/// Листы и имена внешней книги.
pub fn names(part: &str, data: &[u8]) -> Result<Outer, XlsbError> {
    let mut outer = Outer::default();
    for record in Records::open(part, data)? {
        let mut input = record.data;
        match record.id {
            ids::EXTERNAL_SHEETS => outer.sheets = sheets(input).unwrap_or_default(),
            ids::BEGIN_EXTERNAL_NAME => {
                outer.names.push((None, input.string().unwrap_or_default()));
            }
            ids::EXTERNAL_NAME_BITS => {
                let sheet = input.skip(2).and_then(|()| input.u32()).unwrap_or(0);
                if let Some((scope, _)) = outer.names.last_mut() {
                    *scope = (sheet as usize).checked_sub(1);
                }
            }
            _ => {}
        }
    }
    Ok(outer)
}

fn sheets(mut input: Bytes) -> Option<Vec<String>> {
    let count = input.u32()?;
    (0..count).map(|_| input.string()).collect()
}

/// Разметка внешней книги. `None`, если это связь другого вида.
fn relation(data: &[u8]) -> Option<String> {
    let records = Records::open("", data).ok()?;
    let mut begin = records
        .into_iter()
        .find(|record| record.id == ids::BEGIN_EXTERNAL)?;
    (begin.data.u16()? == 0).then(|| begin.data.string())?
}

pub fn read(part: &str, data: &[u8], outer: &Outer, lost: &mut Lost) -> Result<String, XlsbError> {
    let mut output = root("externalLink");
    let Some(relation) = relation(data) else {
        lost.add(Loss::Outer);
        close("externalLink", &mut output);
        return Ok(output);
    };
    Tag::new("externalBook")
        .text("r:id", &relation)
        .open(&mut output);
    if !outer.sheets.is_empty() {
        output.push_str("<sheetNames>");
        for name in &outer.sheets {
            Tag::new("sheetName").text("val", name).empty(&mut output);
        }
        close("sheetNames", &mut output);
    }
    let mut formulas = Vec::new();
    let mut cells = String::new();
    let mut row = None;
    for record in Records::open(part, data)? {
        let mut input = record.data;
        match record.id {
            ids::BEGIN_EXTERNAL_NAME => formulas.push(None),
            ids::EXTERNAL_NAME_FORMULA => {
                if let Some(formula) = formulas.last_mut() {
                    *formula = target(input, &outer.sheets);
                }
            }
            ids::BEGIN_EXTERNAL_TABLE => {
                let sheet = input.u32().unwrap_or(0);
                let is_failed = input.u8().is_some_and(|flags| flags & 1 != 0);
                Tag::new("sheetData")
                    .with("sheetId", sheet)
                    .on("refreshError", is_failed)
                    .open(&mut cells);
            }
            ids::END_EXTERNAL_TABLE => {
                if row.take().is_some() {
                    close("row", &mut cells);
                }
                close("sheetData", &mut cells);
            }
            ids::EXTERNAL_ROW => {
                if row.is_some() {
                    close("row", &mut cells);
                }
                let index = input.u32().unwrap_or(0);
                row = Some(index);
                Tag::new("row")
                    .with("r", u64::from(index) + 1)
                    .open(&mut cells);
            }
            id @ ids::EXTERNAL_BLANK..=ids::EXTERNAL_STRING => {
                if let Some(row) = row {
                    cell(id, input, row, &mut cells);
                }
            }
            _ => {}
        }
    }
    if !outer.names.is_empty() {
        output.push_str("<definedNames>");
        for (index, (sheet, name)) in outer.names.iter().enumerate() {
            let formula = formulas.get(index).cloned().flatten();
            Tag::new("definedName")
                .text("name", name)
                .maybe_text("refersTo", formula.as_deref())
                .maybe("sheetId", *sheet)
                .empty(&mut output);
        }
        close("definedNames", &mut output);
    }
    if !cells.is_empty() {
        Tag::new("sheetDataSet").around(&cells, &mut output);
    }
    close("externalBook", &mut output);
    close("externalLink", &mut output);
    Ok(output)
}

fn cell(id: u16, mut input: Bytes, row: u32, output: &mut String) -> Option<()> {
    let place = Cell::new(row, input.u32()?);
    let (kind, value) = match id {
        ids::EXTERNAL_REAL => (None, number(input.f64()?)),
        ids::EXTERNAL_BOOL => (Some("b"), input.u8()?.min(1).to_string()),
        ids::EXTERNAL_ERROR => {
            let code = error_of(input.u8()?).unwrap_or(ErrorKind::Value);
            (Some("e"), code.code().to_owned())
        }
        ids::EXTERNAL_STRING => (Some("str"), encode(&input.string()?)),
        _ => {
            Tag::new("cell").with("r", place).empty(output);
            return Some(());
        }
    };
    Tag::new("cell")
        .with("r", place)
        .maybe("t", kind)
        .around(&format!("<v>{value}</v>"), output);
    Some(())
}

/// Область, на которую указывает имя внешней книги.
fn target(mut input: Bytes, sheets: &[String]) -> Option<String> {
    if input.u32()? == 0 {
        return None;
    }
    let token = input.u8()?;
    if token == 0x1C {
        return Some("=#REF!".to_owned());
    }
    let (first, last) = (input.i16()?, input.i16()?);
    let name = |index: i16| sheets.get(usize::try_from(index).ok()?);
    let (first, last) = (name(first)?, name(last)?);
    let place = if first == last {
        quote_sheet(first)
    } else {
        quote_sheet(&format!("{first}:{last}"))
    };
    let corner = |row: u16, column: u16| {
        let column = column & 0x3FFF;
        format!("${}${}", column_name(u32::from(column)), u32::from(row) + 1)
    };
    let area = match token {
        0x3A => corner(input.u16()?, input.u16()?),
        0x3B => {
            let (top, bottom) = (input.u16()?, input.u16()?);
            let (left, right) = (input.u16()?, input.u16()?);
            format!("{}:{}", corner(top, left), corner(bottom, right))
        }
        _ => "#REF!".to_owned(),
    };
    Some(format!("={place}!{area}"))
}

/// Листы и имена внешней книги из разметки.
pub fn names_of(tree: &XmlTree) -> Outer {
    let Some(book) = Element::root(tree).child("externalBook") else {
        return Outer::default();
    };
    let list = |group: &'static str, name: &'static str| {
        let group = book.child(group);
        group.into_iter().flat_map(move |group| group.all(name))
    };
    let text =
        |element: Element, name: &str| element.attribute(name).unwrap_or_default().into_owned();
    Outer {
        sheets: list("sheetNames", "sheetName")
            .map(|item| text(item, "val"))
            .collect(),
        names: list("definedNames", "definedName")
            .map(|item| (item.number("sheetId"), text(item, "name")))
            .collect(),
    }
}

pub fn data(tree: &XmlTree, lost: &mut Lost) -> Vec<u8> {
    let mut output = Vec::new();
    let book = Element::root(tree).child("externalBook");
    let mut head = vec![0, 0];
    let relation = book.and_then(Element::relation);
    if relation.is_none() {
        lost.add(Loss::Outer);
    }
    head.put_string(&relation.unwrap_or_default());
    head.put_maybe(None);
    put(&mut output, ids::BEGIN_EXTERNAL, &head);
    let outer = names_of(tree);
    let mut names = Vec::new();
    names.put_u32(outer.sheets.len() as u32);
    for name in &outer.sheets {
        names.put_string(name);
    }
    put(&mut output, ids::EXTERNAL_SHEETS, &names);
    if let Some(book) = book {
        let list = book.child("definedNames");
        for item in list.into_iter().flat_map(|list| list.all("definedName")) {
            put_name(item, &outer.sheets, &mut output);
        }
        let list = book.child("sheetDataSet");
        for sheet in list.into_iter().flat_map(|list| list.all("sheetData")) {
            put_table(sheet, &mut output);
        }
    }
    put(&mut output, ids::END_EXTERNAL, &[]);
    output
}

fn put_name(item: Element, sheets: &[String], output: &mut Vec<u8>) {
    let mut name = Vec::new();
    name.put_string(&item.attribute("name").unwrap_or_default());
    put(output, ids::BEGIN_EXTERNAL_NAME, &name);
    let text = item.attribute("refersTo");
    let formula = text.map(|text| target_data(&text, sheets).unwrap_or(vec![0x1C, 0x17]));
    let formula = formula.unwrap_or_default();
    let mut data = Vec::new();
    data.put_u32(formula.len() as u32);
    data.put(&formula);
    put(output, ids::EXTERNAL_NAME_FORMULA, &data);
    let sheet: Option<u32> = item.number("sheetId");
    let mut bits = vec![0, 0];
    bits.put_u32(sheet.map_or(0, |sheet| sheet + 1));
    bits.put_u8(0);
    put(output, ids::EXTERNAL_NAME_BITS, &bits);
    put(output, ids::END_EXTERNAL_NAME, &[]);
}

/// Обратная запись области: `='Лист'!$A$1:$B$2`.
fn target_data(text: &str, sheets: &[String]) -> Option<Vec<u8>> {
    let (place, area) = text.trim_start_matches('=').rsplit_once('!')?;
    let place = place
        .strip_prefix('\'')
        .and_then(|place| place.strip_suffix('\''));
    let place = place.map_or_else(
        || {
            text.trim_start_matches('=')
                .rsplit_once('!')
                .map(|(place, _)| place.to_owned())
        },
        |place| Some(place.replace("''", "'")),
    )?;
    let find = |name: &str| {
        let index = sheets.iter().position(|sheet| sheet == name)?;
        i16::try_from(index).ok()
    };
    let (first, last) = match place.split_once(':') {
        Some((first, last)) => (find(first)?, find(last)?),
        None => (find(&place)?, find(&place)?),
    };
    let range = Range::parse(&area.replace('$', ""))?;
    // В записи помещаются только первые 256 столбцов и 65 536 строк.
    if range.end.row >= 65_536 || range.end.column >= 256 {
        return None;
    }
    let mut data = vec![if range.is_single() { 0x3A } else { 0x3B }];
    data.put_u16(first as u16);
    data.put_u16(last as u16);
    data.put_u16(range.start.row as u16);
    if range.is_single() {
        data.put_u16(range.start.column as u16);
    } else {
        for value in [range.end.row, range.start.column, range.end.column] {
            data.put_u16(value as u16);
        }
    }
    Some(data)
}

fn put_table(sheet: Element, output: &mut Vec<u8>) {
    let mut data = Vec::new();
    data.put_u32(sheet.number("sheetId").unwrap_or(0));
    data.put_u8(u8::from(sheet.flag("refreshError", false)));
    put(output, ids::BEGIN_EXTERNAL_TABLE, &data);
    for row in sheet.all("row") {
        let index = row.number("r").unwrap_or(1_u32).max(1) - 1;
        let cells: Vec<Element> = row.all("cell").collect();
        if cells.is_empty() {
            continue;
        }
        put(output, ids::EXTERNAL_ROW, &index.to_le_bytes());
        for cell in cells {
            put_cell(cell, output);
        }
    }
    put(output, ids::END_EXTERNAL_TABLE, &[]);
}

fn put_cell(cell: Element, output: &mut Vec<u8>) {
    let mut data = Vec::new();
    data.put_u32(crate::view::cell(cell, "r").column);
    let raw = cell.child("v").map(Element::content);
    let id = match (cell.attribute("t").as_deref(), raw) {
        (_, None) => ids::EXTERNAL_BLANK,
        (Some("b"), Some(raw)) => {
            data.put_u8(u8::from(matches!(raw.trim(), "1" | "true")));
            ids::EXTERNAL_BOOL
        }
        (Some("e"), Some(raw)) => {
            let kind = ErrorKind::parse(raw.trim()).unwrap_or(ErrorKind::Value);
            data.put_u8(error_code(kind));
            ids::EXTERNAL_ERROR
        }
        (None | Some("n"), Some(raw)) => {
            data.put_f64(raw.trim().parse().unwrap_or(0.0));
            ids::EXTERNAL_REAL
        }
        (Some(_), Some(raw)) => {
            data.put_string(&decode(&raw));
            ids::EXTERNAL_STRING
        }
    };
    put(output, id, &data);
}
