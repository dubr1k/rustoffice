//! Главная часть книги: свойства, окна, листы, имена и расчёт.

use ro_calc::Cell;
use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::xml::{XmlTree, escape_text};
use ro_ptg::{Encoded, Kind};

use crate::XlsbError;
use crate::context::{BUILTIN, Context, Formula};
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::protection;
use crate::record::{Fields, PutFields, Records, bits, put};
use crate::registry::{Links, Origin};
use crate::write::cells::put_formula;
use crate::xml::{Element, Tag, close, number, root, word};

const STATES: &[&str] = &["visible", "hidden", "veryHidden"];
const MODES: &[&str] = &["manual", "auto", "autoNoTable"];
const UPDATES: &[&str] = &["userSet", "never", "always"];
const OBJECTS: &[&str] = &["all", "placeholders", "none"];
const WHOLE_BOOK: u32 = u32::MAX;

/// Свойства книги по битам: имя, обычное значение и записано ли наоборот.
const FLAGS: [(&str, u32, bool, bool); 13] = [
    ("date1904", 0, false, false),
    ("showBorderUnselectedTables", 2, true, true),
    ("filterPrivacy", 3, false, false),
    ("promptedSolutions", 4, false, false),
    ("showInkAnnotation", 5, true, false),
    ("backupFile", 6, false, false),
    ("saveExternalLinkValues", 7, true, true),
    ("hidePivotFieldList", 10, false, false),
    ("publishItems", 11, false, false),
    ("checkCompatibility", 12, false, false),
    ("showPivotChartFilter", 15, false, false),
    ("autoCompressPictures", 16, true, false),
    ("refreshAllConnections", 18, false, false),
];

/// Лист в списке книги.
pub struct Sheet {
    pub relation: String,
    pub name: String,
    state: u32,
    id: u32,
}

/// Листы книги по порядку.
pub fn sheets(part: &str, data: &[u8]) -> Result<Vec<Sheet>, XlsbError> {
    let mut output = Vec::new();
    for record in Records::open(part, data)? {
        if record.id == ids::SHEET_ENTRY {
            let mut input = record.data;
            let mut entry = || {
                Some(Sheet {
                    state: input.u32()?,
                    id: input.u32()?,
                    relation: input.string()?,
                    name: input.string()?,
                })
            };
            output.push(entry().ok_or(XlsbError::NotXlsb)?);
        }
    }
    Ok(output)
}

/// `keeps` решает, осталась ли в файле часть, на которую ведёт связь.
pub fn read(
    part: &str,
    data: &[u8],
    context: &Context,
    lost: &mut Lost,
    keeps: impl Fn(&str) -> bool,
) -> Result<String, XlsbError> {
    let (mut properties, mut protection) = (String::new(), String::new());
    let (mut views, mut names) = (String::new(), String::new());
    let (mut version, mut calculation) = (String::new(), String::new());
    let mut hashes = None;
    for record in Records::open(part, data)? {
        let input = record.data;
        match record.id {
            ids::FILE_VERSION => version = read_version(input).unwrap_or_default(),
            ids::BOOK_PROPERTIES => properties = read_properties(input).unwrap_or_default(),
            ids::BOOK_PROTECTION_ISO => hashes = protection::read_book_hash(input),
            ids::BOOK_PROTECTION => {
                protection = protection::read_book(input, hashes.take()).unwrap_or_default();
            }
            ids::BOOK_VIEW => views.push_str(&read_view(input).unwrap_or_default()),
            ids::NAME => {
                if read_name(input, context, &mut names).is_none() {
                    lost.add(Loss::Name);
                }
            }
            ids::CALCULATION => calculation = read_calculation(input).unwrap_or_default(),
            _ => {}
        }
    }
    let mut output = root("workbook");
    output.push_str(&version);
    output.push_str(&properties);
    output.push_str(&protection);
    if !views.is_empty() {
        Tag::new("bookViews").around(&views, &mut output);
    }
    output.push_str("<sheets>");
    for sheet in sheets(part, data)? {
        Tag::new("sheet")
            .text("name", &sheet.name)
            .with("sheetId", sheet.id)
            .maybe(
                "state",
                word(STATES, sheet.state).filter(|_| sheet.state != 0),
            )
            .text("r:id", &sheet.relation)
            .empty(&mut output);
    }
    close("sheets", &mut output);
    let mut outer = String::new();
    for (relation, _) in context.outer.iter().filter(|(relation, _)| keeps(relation)) {
        Tag::new("externalReference")
            .text("r:id", relation)
            .empty(&mut outer);
    }
    if !outer.is_empty() {
        Tag::new("externalReferences").around(&outer, &mut output);
    }
    if !names.is_empty() {
        Tag::new("definedNames").around(&names, &mut output);
    }
    output.push_str(&calculation);
    close("workbook", &mut output);
    Ok(output)
}

fn read_version(mut input: Bytes) -> Option<String> {
    input.skip(16)?;
    let mut tag = Tag::new("fileVersion");
    for name in ["appName", "lastEdited", "lowestEdited", "rupBuild"] {
        tag = tag.text(name, &input.string()?);
    }
    let mut output = String::new();
    tag.empty(&mut output);
    Some(output)
}

fn read_properties(mut input: Bytes) -> Option<String> {
    let flags = input.u32()?;
    let theme = input.u32()?;
    let name = input.string()?;
    let mut tag = Tag::new("workbookPr");
    for (name, bit, default, is_inverted) in FLAGS {
        let value = (flags >> bit & 1 != 0) != is_inverted;
        tag = tag.maybe(name, (value != default).then_some(u8::from(value)));
    }
    let choice = |words, index: u32| word(words, index).filter(|_| index != 0);
    let mut output = String::new();
    tag.maybe("updateLinks", choice(UPDATES, flags >> 8 & 3))
        .maybe("showObjects", choice(OBJECTS, flags >> 13 & 3))
        .maybe_text("codeName", (!name.is_empty()).then_some(name.as_str()))
        .maybe("defaultThemeVersion", (theme != 0).then_some(theme))
        .empty(&mut output);
    Some(output)
}

fn read_view(mut input: Bytes) -> Option<String> {
    let place = [input.i32()?, input.i32()?, input.i32()?, input.i32()?];
    let (ratio, first, active) = (input.u32()?, input.u32()?, input.u32()?);
    let flags = input.u8()?;
    let on = |bit: u8| flags >> bit & 1 != 0;
    let state = match flags & 3 {
        0 => None,
        1 => Some("hidden"),
        _ => Some("veryHidden"),
    };
    let mut output = String::new();
    Tag::new("workbookView")
        .maybe("visibility", state)
        .on("minimized", on(2))
        .off("showHorizontalScroll", on(3))
        .off("showVerticalScroll", on(4))
        .off("showSheetTabs", on(5))
        .with("xWindow", place[0])
        .with("yWindow", place[1])
        .with("windowWidth", place[2].max(0))
        .with("windowHeight", place[3].max(0))
        .maybe("tabRatio", (ratio != 600).then_some(ratio))
        .maybe("firstSheet", (first != 0).then_some(first))
        .maybe("activeTab", (active != 0).then_some(active))
        .off("autoFilterDateGrouping", on(6))
        .empty(&mut output);
    Some(output)
}

/// Имя книги. Имена функций, добавленные ради формул, пропускаются: в XLSX
/// они записаны прямо в формулах.
fn read_name(mut input: Bytes, context: &Context, output: &mut String) -> Option<()> {
    let name = crate::context::name(input)?;
    let flags = input.u32()?;
    let on = |bit: u32| flags >> bit & 1 != 0;
    input.skip(1)?;
    let sheet = input.u32()?;
    input.string()?;
    if on(17) || name.starts_with("_xl") && !name.starts_with(BUILTIN) {
        return Some(());
    }
    let formula = context.formula(&mut input, Cell::new(0, 0), true);
    let comment = input.maybe_string()?;
    let is_procedure = on(3);
    let text = match formula {
        Formula::Text(text) => text,
        Formula::Missing if is_procedure => return Some(()),
        _ => return None,
    };
    // Функции макросов: своей формулы у них нет.
    if on(0) && is_procedure && text.starts_with('#') {
        return Some(());
    }
    Tag::new("definedName")
        .text("name", &name)
        .maybe_text(
            "comment",
            comment.as_deref().filter(|text| !text.is_empty()),
        )
        .maybe("localSheetId", (sheet != WHOLE_BOOK).then_some(sheet))
        .on("hidden", on(0))
        .on("function", on(1))
        .on("vbProcedure", on(2))
        .open(output);
    output.push_str(&escape_text(&text));
    close("definedName", output);
    Some(())
}

fn read_calculation(mut input: Bytes) -> Option<String> {
    let engine = input.u32()?;
    let mode = input.u32()?;
    let count = input.u32()?;
    let delta = input.f64()?;
    let threads = input.i32()?;
    let flags = input.u16()?;
    let on = |bit: u16| flags >> bit & 1 != 0;
    let mut output = String::new();
    Tag::new("calcPr")
        .with("calcId", engine)
        .maybe("calcMode", word(MODES, mode).filter(|_| mode != 1))
        .on("fullCalcOnLoad", on(0))
        .maybe("refMode", (!on(1)).then_some("R1C1"))
        .on("iterate", on(2))
        .maybe("iterateCount", (count != 100).then_some(count))
        .maybe("iterateDelta", (delta != 0.001).then(|| number(delta)))
        .off("fullPrecision", on(3))
        .off("calcCompleted", !on(4))
        .off("calcOnSave", on(5))
        .off("concurrentCalc", on(6))
        .maybe("concurrentManualCount", on(7).then_some(threads.max(1)))
        .on("forceFullCalc", on(8))
        .empty(&mut output);
    Some(output)
}

/// Заносит в книгу листы и имена до записи формул.
pub fn register(tree: &XmlTree, links: &mut Links) {
    let book = Element::root(tree);
    let list = |group: &'static str, name: &'static str| {
        let group = book.child(group);
        group.into_iter().flat_map(move |group| group.all(name))
    };
    for sheet in list("sheets", "sheet") {
        let name = sheet.attribute("name").unwrap_or_default();
        links.sheets.push(name.into_owned());
    }
    for (index, name) in list("definedNames", "definedName").enumerate() {
        links.names.push(crate::registry::Name {
            name: name.attribute("name").unwrap_or_default().into_owned(),
            sheet: name.number("localSheetId"),
            origin: Origin::Defined(index),
        });
    }
}

/// Имена с формулами. Записываются раньше остальной книги: их формулы сами
/// могут добавить ссылки.
pub fn formulas(tree: &XmlTree, links: &mut Links, lost: &mut Lost) -> Vec<Option<Encoded>> {
    let list = Element::root(tree).child("definedNames");
    let names: Vec<Element> = list
        .into_iter()
        .flat_map(|list| list.all("definedName"))
        .collect();
    links.cell = None;
    names
        .into_iter()
        .map(|name| {
            links.sheet = name.number("localSheetId");
            let formula = links.encode(&name.content(), Kind::Name, Cell::new(0, 0));
            if formula.is_none() {
                lost.add(Loss::Name);
            }
            formula
        })
        .collect()
}

pub fn data(tree: &XmlTree, links: &Links, formulas: &[Option<Encoded>]) -> Vec<u8> {
    let book = Element::root(tree);
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_BOOK, &[]);
    if let Some(node) = book.child("fileVersion") {
        let mut data = vec![0; 16];
        for name in ["appName", "lastEdited", "lowestEdited", "rupBuild"] {
            data.put_string(&node.attribute(name).unwrap_or_default());
        }
        put(&mut output, ids::FILE_VERSION, &data);
    }
    put_properties(book, &mut output);
    protection::put_book(book, &mut output);
    put_views(book, &mut output);
    put(&mut output, ids::BEGIN_SHEETS, &[]);
    let sheets = book.child("sheets");
    for (index, sheet) in sheets
        .into_iter()
        .flat_map(|list| list.all("sheet"))
        .enumerate()
    {
        let mut data = Vec::new();
        data.put_u32(sheet.choice("state", STATES).unwrap_or(0));
        data.put_u32(sheet.number("sheetId").unwrap_or(index as u32 + 1));
        data.put_string(&sheet.relation().unwrap_or_default());
        data.put_string(&sheet.attribute("name").unwrap_or_default());
        put(&mut output, ids::SHEET_ENTRY, &data);
    }
    put(&mut output, ids::END_SHEETS, &[]);
    links.put(&mut output);
    let list = book.child("definedNames");
    let defined: Vec<Element> = list
        .into_iter()
        .flat_map(|list| list.all("definedName"))
        .collect();
    for name in &links.names {
        let own = match name.origin {
            Origin::Defined(index) => defined.get(index).copied().zip(formulas.get(index)),
            Origin::Future | Origin::Unknown => None,
        };
        let data = match own {
            Some((node, formula)) => name_data(node, formula.as_ref()),
            None => function_data(&name.name, name.origin),
        };
        put(&mut output, ids::NAME, &data);
    }
    put_calculation(book, &mut output);
    put(&mut output, ids::END_BOOK, &[]);
    output
}

fn put_properties(book: Element, output: &mut Vec<u8>) {
    let node = book.child("workbookPr");
    let mut flags = 0;
    for (name, bit, default, is_inverted) in FLAGS {
        let value = node.map_or(default, |node| node.flag(name, default));
        flags |= u32::from(value != is_inverted) << bit;
    }
    let choice = |name: &str, words| node.and_then(|node| node.choice(name, words)).unwrap_or(0);
    flags |= choice("updateLinks", UPDATES) << 8 | choice("showObjects", OBJECTS) << 13;
    let mut data = Vec::new();
    data.put_u32(flags);
    data.put_u32(
        node.and_then(|node| node.number("defaultThemeVersion"))
            .unwrap_or(0),
    );
    let name = node.and_then(|node| node.attribute("codeName"));
    data.put_string(&name.unwrap_or_default());
    put(output, ids::BOOK_PROPERTIES, &data);
}

fn put_views(book: Element, output: &mut Vec<u8>) {
    let Some(list) = book.child("bookViews") else {
        return;
    };
    put(output, ids::BEGIN_BOOK_VIEWS, &[]);
    for view in list.all("workbookView") {
        let mut data = Vec::new();
        for (name, default) in [
            ("xWindow", 0),
            ("yWindow", 0),
            ("windowWidth", 28_800),
            ("windowHeight", 17_000),
            ("tabRatio", 600),
            ("firstSheet", 0),
            ("activeTab", 0),
        ] {
            data.put_i32(view.number(name).unwrap_or(default));
        }
        let state = view.attribute("visibility");
        let is_very = state.as_deref() == Some("veryHidden");
        data.put_u8(bits(&[
            is_very || state.as_deref() == Some("hidden"),
            is_very,
            view.flag("minimized", false),
            view.flag("showHorizontalScroll", true),
            view.flag("showVerticalScroll", true),
            view.flag("showSheetTabs", true),
            view.flag("autoFilterDateGrouping", true),
        ]) as u8);
        put(output, ids::BOOK_VIEW, &data);
    }
    put(output, ids::END_BOOK_VIEWS, &[]);
}

/// Формула без значения: имя осталось, а записать его формулу нельзя.
fn broken(code: u8) -> Encoded {
    Encoded {
        tokens: vec![0x1C, code],
        extra: Vec::new(),
    }
}

fn name_data(node: Element, formula: Option<&Encoded>) -> Vec<u8> {
    let name = node.attribute("name").unwrap_or_default();
    let builtin = name.strip_prefix(BUILTIN);
    let is_procedure = node.flag("function", false) || node.flag("vbProcedure", false);
    let mut data = Vec::new();
    data.put_u32(bits(&[
        node.flag("hidden", false),
        node.flag("function", false),
        node.flag("vbProcedure", false),
        is_procedure,
        false,
        builtin.is_some(),
    ]));
    data.put_u8(0);
    data.put_u32(node.number("localSheetId").unwrap_or(WHOLE_BOOK));
    data.put_string(builtin.unwrap_or(&name));
    let missing = broken(0x17);
    put_formula(formula.unwrap_or(&missing), &mut data);
    data.put_maybe(node.attribute("comment").as_deref());
    if is_procedure {
        for _ in 0..4 {
            data.put_maybe(None);
        }
    }
    data
}

/// Имя новой функции или функции макроса. Формула у него — ошибка `#NAME?`.
fn function_data(name: &str, origin: Origin) -> Vec<u8> {
    let mut data = Vec::new();
    // Скрытое, функция, процедура; функции макросов отмечены отдельно.
    let is_macro = origin == Origin::Unknown;
    data.put_u32(bits(&[true, true, is_macro, true]) | u32::from(!is_macro) << 17);
    data.put_u8(0);
    data.put_u32(WHOLE_BOOK);
    data.put_string(name);
    put_formula(&broken(0x1D), &mut data);
    for _ in 0..5 {
        data.put_maybe(None);
    }
    data
}

fn put_calculation(book: Element, output: &mut Vec<u8>) {
    let Some(node) = book.child("calcPr") else {
        return;
    };
    let mut data = Vec::new();
    data.put_u32(node.number("calcId").unwrap_or(0));
    data.put_u32(node.choice("calcMode", MODES).unwrap_or(1));
    data.put_u32(node.number("iterateCount").unwrap_or(100));
    data.put_f64(node.number("iterateDelta").unwrap_or(0.001));
    let threads: Option<i32> = node.number("concurrentManualCount");
    data.put_i32(threads.unwrap_or(1));
    data.put_u16(bits(&[
        node.flag("fullCalcOnLoad", false),
        node.attribute("refMode").as_deref() != Some("R1C1"),
        node.flag("iterate", false),
        node.flag("fullPrecision", true),
        !node.flag("calcCompleted", true),
        node.flag("calcOnSave", true),
        node.flag("concurrentCalc", true),
        threads.is_some(),
        node.flag("forceFullCalc", false),
    ]) as u16);
    put(output, ids::CALCULATION, &data);
}
