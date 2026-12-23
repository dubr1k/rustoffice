//! Таблицы листа.

use ro_calc::Cell;
use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::xml::{XmlTree, escape_text};
use ro_ptg::{Kind, TableNames};

use crate::XlsbError;
use crate::context::Context;
use crate::lost::{Loss, Lost};
use crate::record::{Fields, PutFields, Records, bits, put};
use crate::registry::Links;
use crate::view::ranges;
use crate::write::cells::put_formula;
use crate::xml::{Element, Tag, close, root, word};
use crate::{filter, ids};

const TOTALS: &[&str] = &[
    "none",
    "average",
    "count",
    "countNums",
    "max",
    "min",
    "stdDev",
    "sum",
    "var",
    "custom",
];

/// Оформление заголовка, данных, итогов и их рамок.
const LOOKS: [&str; 6] = [
    "headerRowDxfId",
    "dataDxfId",
    "totalsRowDxfId",
    "tableBorderDxfId",
    "headerRowBorderDxfId",
    "totalsRowBorderDxfId",
];
const STYLES: [&str; 3] = ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"];
const COLUMN_LOOKS: [&str; 3] = ["headerRowDxfId", "dataDxfId", "totalsRowDxfId"];

/// Имя таблицы и столбцов: нужны формулам раньше остального.
pub fn names(part: &str, data: &[u8]) -> Result<Option<(u32, TableNames)>, XlsbError> {
    let mut id = None;
    let mut names = TableNames::default();
    for record in Records::open(part, data)? {
        let mut input = record.data;
        match record.id {
            ids::BEGIN_TABLE => {
                let mut head = || {
                    input.skip(20)?;
                    let id = input.u32()?;
                    input.skip(4 * 10)?;
                    let own = input.maybe_string()?;
                    Some((id, input.string().or(own)?))
                };
                if let Some((number, name)) = head() {
                    id = Some(number);
                    names.name = name;
                }
            }
            ids::BEGIN_TABLE_COLUMN => {
                let mut name = || {
                    input.skip(24)?;
                    let own = input.maybe_string()?;
                    input.maybe_string()?.or(own)
                };
                names.columns.push(name().unwrap_or_default());
            }
            _ => {}
        }
    }
    Ok(id.map(|id| (id, names)))
}

pub fn read(
    part: &str,
    data: &[u8],
    context: &Context,
    lost: &mut Lost,
) -> Result<String, XlsbError> {
    let mut output = String::new();
    let mut origin = Cell::new(0, 0);
    // Содержимое текущего столбца и его тег.
    let mut column: Option<(Tag, String)> = None;
    for record in Records::open(part, data)? {
        let mut input = record.data;
        match record.id {
            ids::BEGIN_TABLE => {
                let mut peek = input;
                origin = peek.range().map_or(origin, |range| range.start);
                output = head(input).ok_or(XlsbError::NotXlsb)?;
            }
            ids::BEGIN_TABLE_COLUMNS => {
                let count = input.u32().unwrap_or(0);
                Tag::new("tableColumns")
                    .with("count", count)
                    .open(&mut output);
            }
            ids::END_TABLE_COLUMNS => close("tableColumns", &mut output),
            ids::BEGIN_TABLE_COLUMN => {
                let tag = column_head(input).unwrap_or(Tag::new("tableColumn"));
                column = Some((tag, String::new()));
            }
            ids::COLUMN_FORMULA | ids::TOTAL_FORMULA => {
                let name = if record.id == ids::COLUMN_FORMULA {
                    "calculatedColumnFormula"
                } else {
                    "totalsRowFormula"
                };
                let is_array = input.u8().is_some_and(|flags| flags & 2 != 0);
                match context.formula(&mut input, origin, false).text() {
                    Some(text) => {
                        if let Some((_, content)) = &mut column {
                            Tag::new(name)
                                .on("array", is_array)
                                .around(&escape_text(&text), content);
                        }
                    }
                    None => lost.add(Loss::ColumnFormula),
                }
            }
            ids::END_TABLE_COLUMN => {
                if let Some((tag, content)) = column.take() {
                    tag.around(&content, &mut output);
                }
            }
            ids::TABLE_STYLE_USE => {
                let flags = input.u16().unwrap_or(0);
                let name = input.maybe_string().flatten();
                Tag::new("tableStyleInfo")
                    .maybe_text("name", name.as_deref())
                    .with("showFirstColumn", flags & 1)
                    .with("showLastColumn", flags >> 1 & 1)
                    .with("showRowStripes", flags >> 2 & 1)
                    .with("showColumnStripes", flags >> 3 & 1)
                    .empty(&mut output);
            }
            _ => {
                filter::read(record, &mut output);
            }
        }
    }
    close("table", &mut output);
    Ok(output)
}

fn head(mut input: Bytes) -> Option<String> {
    let range = input.range()?;
    input.skip(4)?;
    let id = input.u32()?;
    let (headers, totals) = (input.u32()?, input.u32()?);
    let flags = input.u32()?;
    let mut looks = [0; 6];
    for look in &mut looks {
        *look = input.u32()?;
    }
    input.skip(4)?;
    let name = input.maybe_string()?;
    let shown = input.maybe_string()?;
    let comment = input.maybe_string()?;
    let mut output = root("table");
    // Корневой тег дополняется атрибутами.
    output.pop();
    let mut tag = Tag::new("table")
        .with("id", id)
        .maybe_text("name", name.as_deref().or(shown.as_deref()))
        .maybe_text("displayName", shown.as_deref().or(name.as_deref()))
        .maybe_text(
            "comment",
            comment.as_deref().filter(|text| !text.is_empty()),
        )
        .with("ref", range)
        .maybe("headerRowCount", (headers != 1).then_some(headers))
        .maybe("totalsRowCount", (totals != 0).then_some(totals))
        .maybe(
            "totalsRowShown",
            (totals == 0 && flags & 1 == 0).then_some(0),
        )
        .on("insertRow", flags & 4 != 0)
        .on("insertRowShift", flags & 8 != 0)
        .on("published", flags & 16 != 0);
    for (name, look) in LOOKS.iter().zip(looks) {
        tag = tag.maybe(name, (look != u32::MAX).then_some(look));
    }
    for name in STYLES {
        tag = tag.maybe_text(name, input.maybe_string()?.as_deref());
    }
    output.push_str(tag.attributes());
    output.push('>');
    Some(output)
}

fn column_head(mut input: Bytes) -> Option<Tag> {
    let id = input.u32()?;
    let total = input.u32()?;
    let looks = [input.u32()?, input.u32()?, input.u32()?];
    input.skip(4)?;
    let own = input.maybe_string()?;
    let caption = input.maybe_string()?;
    let label = input.maybe_string()?;
    let mut tag = Tag::new("tableColumn")
        .with("id", id)
        .text("name", &caption.or(own).unwrap_or_default())
        .maybe(
            "totalsRowFunction",
            word(TOTALS, total).filter(|_| total != 0),
        )
        .maybe_text("totalsRowLabel", label.as_deref());
    for (name, look) in COLUMN_LOOKS.iter().zip(looks) {
        tag = tag.maybe(name, (look != u32::MAX).then_some(look));
    }
    for name in STYLES {
        tag = tag.maybe_text(name, input.maybe_string()?.as_deref());
    }
    Some(tag)
}

/// Заносит таблицу в книгу, чтобы на неё могли сослаться формулы.
pub fn register(tree: &XmlTree, sheet: usize, links: &mut Links) {
    let table = Element::root(tree);
    let Some(range) = ranges(table, "ref").first().copied() else {
        return;
    };
    let name = table.attribute("displayName").or(table.attribute("name"));
    let mut names = vec![name.unwrap_or_default().into_owned()];
    if let Some(list) = table.child("tableColumns") {
        names.extend(list.all("tableColumn").map(|column| {
            let name = column.attribute("name").unwrap_or_default();
            ro_xlsx::text::decode(&name).into_owned()
        }));
    }
    let id = table.number("id").unwrap_or(1);
    links.add_table(sheet, id, range, names);
}

pub fn data(tree: &XmlTree, links: &mut Links, lost: &mut Lost) -> Option<Vec<u8>> {
    let table = Element::root(tree);
    let range = ranges(table, "ref").first().copied()?;
    let text = |name: &str| table.attribute(name);
    let look = |element: Element, name: &str| element.number(name).unwrap_or(u32::MAX);
    let mut head = Vec::new();
    head.put_range(range);
    head.put_u32(0);
    head.put_u32(table.number("id").unwrap_or(1));
    head.put_u32(table.number("headerRowCount").unwrap_or(1));
    let totals: u32 = table.number("totalsRowCount").unwrap_or(0);
    head.put_u32(totals);
    head.put_u32(bits(&[
        totals != 0 || table.flag("totalsRowShown", true),
        false,
        table.flag("insertRow", false),
        table.flag("insertRowShift", false),
        table.flag("published", false),
    ]));
    for name in LOOKS {
        head.put_u32(look(table, name));
    }
    head.put_u32(0);
    let shown = text("displayName").or_else(|| text("name"));
    head.put_maybe(text("name").or_else(|| shown.clone()).as_deref());
    head.put_maybe(shown.as_deref());
    head.put_maybe(text("comment").as_deref());
    for name in STYLES {
        head.put_maybe(text(name).as_deref());
    }
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_TABLE, &head);
    filter::put_all(table, &mut output);
    let columns: Vec<Element> = table
        .child("tableColumns")
        .map(|list| list.all("tableColumn").collect())
        .unwrap_or_default();
    put(
        &mut output,
        ids::BEGIN_TABLE_COLUMNS,
        &(columns.len() as u32).to_le_bytes(),
    );
    links.cell = Some(range.start);
    for column in columns {
        put_column(column, range.start, links, lost, &mut output);
    }
    put(&mut output, ids::END_TABLE_COLUMNS, &[]);
    let style = table.child("tableStyleInfo");
    let flags = [
        "showFirstColumn",
        "showLastColumn",
        "showRowStripes",
        "showColumnStripes",
    ];
    let flags = flags.map(|name| style.is_some_and(|style| style.flag(name, false)));
    let mut data = Vec::new();
    data.put_u16(bits(&flags) as u16);
    data.put_maybe(style.and_then(|style| style.attribute("name")).as_deref());
    put(&mut output, ids::TABLE_STYLE_USE, &data);
    put(&mut output, ids::END_TABLE, &[]);
    Some(output)
}

fn put_column(
    column: Element,
    origin: Cell,
    links: &mut Links,
    lost: &mut Lost,
    output: &mut Vec<u8>,
) {
    let mut data = Vec::new();
    data.put_u32(column.number("id").unwrap_or(1));
    let total = column.choice("totalsRowFunction", TOTALS).unwrap_or(0);
    data.put_u32(total);
    for name in COLUMN_LOOKS {
        data.put_u32(column.number(name).unwrap_or(u32::MAX));
    }
    data.put_u32(0);
    // Имя обычного столбца записывается подписью.
    data.put_maybe(None);
    let name = column.attribute("name").unwrap_or_default();
    data.put_maybe(Some(&ro_xlsx::text::decode(&name)));
    let label = column.attribute("totalsRowLabel");
    data.put_maybe(label.as_deref());
    for name in STYLES {
        data.put_maybe(column.attribute(name).as_deref());
    }
    put(output, ids::BEGIN_TABLE_COLUMN, &data);
    for (name, id) in [
        ("calculatedColumnFormula", ids::COLUMN_FORMULA),
        ("totalsRowFormula", ids::TOTAL_FORMULA),
    ] {
        let Some(node) = column.child(name) else {
            continue;
        };
        let is_array = node.flag("array", false);
        let kind = if is_array { Kind::Array } else { Kind::Cell };
        match links.encode(&node.content(), kind, origin) {
            Some(formula) => {
                let mut data = vec![u8::from(is_array) << 1];
                put_formula(&formula, &mut data);
                put(output, id, &data);
            }
            None => lost.add(Loss::ColumnFormula),
        }
    }
    put(output, ids::END_TABLE_COLUMN, &[]);
}
