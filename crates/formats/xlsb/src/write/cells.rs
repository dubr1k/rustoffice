//! Ячейки листа из разметки `sheetData`.

use std::collections::HashMap;

use ro_calc::syntax::{Expr, PrintStyle, RefStyle, offset_references, parse, print};
use ro_calc::{Cell, ErrorKind, MAX_COLUMNS, MAX_ROWS, Range};
use ro_codecs::bytes::Put;
use ro_i18n::Language;
use ro_ptg::{Encoded, Kind, error_code};
use ro_xlsx::iso_date;
use ro_xlsx::text::decode;

use crate::ids;
use crate::lost::{Loss, Lost};
use crate::record::{PutFields, bits, put};
use crate::registry::Links;
use crate::rich;
use crate::styles::Styles;
use crate::xml::Element;

/// Сохранённое значение ячейки.
enum Stored {
    Blank,
    Number(f64),
    Bool(bool),
    Error(u8),
    Shared(u32),
    Text(String),
}

pub struct Cells<'a> {
    pub links: &'a mut Links,
    pub styles: &'a mut Styles,
    /// Общие строки без оформления: у формул текст хранится в ячейке.
    pub strings: &'a [String],
    /// Какие номера метаданных отмечают динамический массив.
    pub dynamic: &'a [bool],
    pub sheet: usize,
    pub lost: &'a mut Lost,
    shared: HashMap<u32, (Cell, Expr)>,
    /// Первая ячейка и область каждого массива.
    arrays: Vec<(Cell, Range)>,
    /// Понадобилось ли описание динамических массивов.
    pub has_dynamic: bool,
}

/// Формула ячейки и запись, которая следует за ней. У таблицы данных своей
/// формулы в ячейке нет.
struct Recipe {
    encoded: Option<Encoded>,
    owner: Option<(u16, Vec<u8>)>,
}

impl<'a> Cells<'a> {
    pub fn new(
        links: &'a mut Links,
        styles: &'a mut Styles,
        strings: &'a [String],
        dynamic: &'a [bool],
        sheet: usize,
        lost: &'a mut Lost,
    ) -> Self {
        Self {
            links,
            styles,
            strings,
            dynamic,
            sheet,
            lost,
            shared: HashMap::new(),
            arrays: Vec::new(),
            has_dynamic: false,
        }
    }

    pub fn write(&mut self, data: Element, output: &mut Vec<u8>) {
        put(output, ids::BEGIN_CELLS, &[]);
        let mut next = 0;
        for row in data.all("row") {
            let index = row
                .number::<u32>("r")
                .map_or(next, |row| row.saturating_sub(1));
            if index >= MAX_ROWS {
                break;
            }
            next = index + 1;
            let mut cells = Vec::new();
            let mut spans = Vec::new();
            let mut column = 0;
            for cell in row.all("c") {
                let place = cell.attribute("r").and_then(|text| Cell::parse(&text));
                let place = Cell::new(index, place.map_or(column, |place| place.column));
                column = place.column + 1;
                if place.column >= MAX_COLUMNS {
                    break;
                }
                spans.push(place.column);
                self.cell(cell, place, &mut cells);
            }
            put(output, ids::ROW, &header(row, index, &spans));
            output.append(&mut cells);
        }
        put(output, ids::END_CELLS, &[]);
    }

    fn cell(&mut self, cell: Element, place: Cell, output: &mut Vec<u8>) {
        let mut head = Vec::new();
        head.put_u32(place.column);
        let style = cell.number("s").unwrap_or(0_u32) & 0x00FF_FFFF;
        head.put_u32(style | u32::from(cell.flag("ph", false)) << 24);
        if cell.attribute("vm").is_some() {
            self.lost.add(Loss::RichValue);
        }
        let stored = self.stored(cell);
        let recipe = self.recipe(cell, place, output);
        let owner = recipe.as_ref().and_then(|recipe| recipe.owner.as_ref());
        if let Some(encoded) = recipe.as_ref().and_then(|recipe| recipe.encoded.as_ref()) {
            let id = result(&stored, self.strings, &mut head);
            head.put_u16(0);
            put_formula(encoded, &mut head);
            put(output, id, &head);
            if let Some((id, data)) = owner {
                put(output, *id, data);
            }
            return;
        }
        let id = match stored {
            Stored::Blank => ids::CELL_BLANK,
            Stored::Number(value) => {
                head.put_f64(value);
                ids::CELL_REAL
            }
            Stored::Bool(value) => {
                head.put_u8(u8::from(value));
                ids::CELL_BOOL
            }
            Stored::Error(code) => {
                head.put_u8(code);
                ids::CELL_ERROR
            }
            Stored::Shared(index) => {
                head.put_u32(index);
                ids::CELL_SHARED
            }
            Stored::Text(text) => match cell.child("is") {
                Some(inline) if inline.child("r").is_some() => {
                    head.put(&rich::data(inline, self.styles, false));
                    ids::CELL_RICH
                }
                _ => {
                    head.put_string(&text);
                    ids::CELL_STRING
                }
            },
        };
        put(output, id, &head);
        if let Some((id, data)) = owner {
            put(output, *id, data);
        }
    }

    fn stored(&self, cell: Element) -> Stored {
        let kind = cell.attribute("t");
        if kind.as_deref() == Some("inlineStr") {
            return Stored::Text(cell.child("is").map(rich::plain).unwrap_or_default());
        }
        let Some(raw) = cell.child("v").map(Element::content) else {
            return Stored::Blank;
        };
        let raw_number = raw.trim();
        match kind.as_deref() {
            Some("s") => raw_number.parse().map_or(Stored::Blank, Stored::Shared),
            Some("str") => Stored::Text(decode(&raw).into_owned()),
            Some("b") => Stored::Bool(matches!(raw_number, "1" | "true")),
            Some("e") => {
                let kind = ErrorKind::parse(raw_number).unwrap_or(ErrorKind::Value);
                Stored::Error(error_code(kind))
            }
            Some("d") => iso_date(raw_number).map_or(Stored::Blank, Stored::Number),
            _ => match raw_number.parse::<f64>() {
                Ok(value) if value.is_finite() => Stored::Number(value),
                _ => Stored::Blank,
            },
        }
    }

    /// Собирает формулу. Когда двоичная запись её не выражает, остаётся
    /// последнее значение.
    fn recipe(&mut self, cell: Element, place: Cell, output: &mut Vec<u8>) -> Option<Recipe> {
        let Some(node) = cell.child("f") else {
            let area = self.arrays.iter().find(|(_, range)| range.contains(place));
            return area.map(|(owner, _)| Recipe {
                encoded: Some(member(*owner)),
                owner: None,
            });
        };
        self.links.sheet = Some(self.sheet);
        self.links.cell = Some(place);
        let recipe = match node.attribute("t").as_deref() {
            Some("array") => {
                let index: Option<usize> = cell.number("cm");
                let index = index.and_then(|index| index.checked_sub(1));
                let is_dynamic = index.and_then(|at| self.dynamic.get(at)) == Some(&true);
                let recipe = self.array(node, place);
                if is_dynamic && recipe.is_some() {
                    self.has_dynamic = true;
                    put(output, ids::CELL_META, &1_u32.to_le_bytes());
                }
                recipe
            }
            Some("dataTable") => data_table(node),
            Some("shared") => self
                .shared(node, place)
                .and_then(|text| self.plain(&text, place)),
            _ => self.plain(&node.content(), place),
        };
        if recipe.is_none() {
            self.lost.formula(self.sheet, place);
        }
        recipe
    }

    fn plain(&mut self, text: &str, place: Cell) -> Option<Recipe> {
        Some(Recipe {
            encoded: Some(self.links.encode(text, Kind::Cell, place)?),
            owner: None,
        })
    }

    /// Текст общей формулы для этой ячейки.
    fn shared(&mut self, node: Element, place: Cell) -> Option<String> {
        let index = node.number("si").unwrap_or(0);
        let text = node.content();
        if !text.trim().is_empty() {
            let expr = parse(&text, Language::English, RefStyle::A1, place).ok();
            if let Some(expr) = expr {
                self.shared.insert(index, (place, expr));
            }
            return Some(text);
        }
        let (owner, expr) = self.shared.get(&index)?;
        let rows = i64::from(place.row) - i64::from(owner.row);
        let columns = i64::from(place.column) - i64::from(owner.column);
        let expr = offset_references(expr.clone(), rows, columns);
        Some(print(&expr, PrintStyle::file()))
    }

    fn array(&mut self, node: Element, place: Cell) -> Option<Recipe> {
        let range = node.attribute("ref").and_then(|text| Range::parse(&text));
        let range = range.filter(|range| range.start == place);
        let range = range.unwrap_or(Range::cell(place));
        let encoded = self.links.encode(&node.content(), Kind::Array, place)?;
        let mut data = Vec::new();
        data.put_range(range);
        data.put_u8(u8::from(node.flag("aca", false)));
        put_formula(&encoded, &mut data);
        self.arrays.push((place, range));
        Some(Recipe {
            encoded: Some(member(place)),
            owner: Some((ids::ARRAY_FORMULA, data)),
        })
    }
}

/// Ссылка на ячейку, где записана формула массива.
fn member(owner: Cell) -> Encoded {
    let mut encoded = Encoded::default();
    encoded.tokens.put_u8(0x01);
    encoded.tokens.put_u32(owner.row);
    encoded.extra.put_u32(owner.column);
    encoded
}

fn data_table(node: Element) -> Option<Recipe> {
    let range = node.attribute("ref").and_then(|text| Range::parse(&text))?;
    let input = |name: &str| node.attribute(name).and_then(|text| Cell::parse(&text));
    let mut data = Vec::new();
    data.put_range(range);
    for name in ["r1", "r2"] {
        let cell = input(name).unwrap_or(Cell::new(0, 0));
        data.put_u32(cell.row);
        data.put_u32(cell.column);
    }
    let flags = ["dtr", "dt2D", "del1", "del2"].map(|name| node.flag(name, false));
    data.put_u8(bits(&flags) as u8);
    Some(Recipe {
        encoded: None,
        owner: Some((ids::DATA_TABLE, data)),
    })
}

pub fn put_formula(encoded: &Encoded, output: &mut Vec<u8>) {
    output.put_u32(encoded.tokens.len() as u32);
    output.put(&encoded.tokens);
    output.put_u32(encoded.extra.len() as u32);
    output.put(&encoded.extra);
}

/// Записывает последнее значение формулы и возвращает номер записи.
fn result(stored: &Stored, strings: &[String], head: &mut Vec<u8>) -> u16 {
    match stored {
        Stored::Blank => {
            head.put_f64(0.0);
            ids::FORMULA_NUMBER
        }
        Stored::Number(value) => {
            head.put_f64(*value);
            ids::FORMULA_NUMBER
        }
        Stored::Bool(value) => {
            head.put_u8(u8::from(*value));
            ids::FORMULA_BOOL
        }
        Stored::Error(code) => {
            head.put_u8(*code);
            ids::FORMULA_ERROR
        }
        Stored::Shared(index) => {
            let text = strings.get(*index as usize);
            head.put_string(text.map_or("", String::as_str));
            ids::FORMULA_STRING
        }
        Stored::Text(text) => {
            head.put_string(text);
            ids::FORMULA_STRING
        }
    }
}

/// Запись строки. `columns` — столбцы её ячеек по порядку.
fn header(row: Element, index: u32, columns: &[u32]) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u32(index);
    let has_style = row.flag("customFormat", false);
    data.put_u32(if has_style {
        row.number("s").unwrap_or(0)
    } else {
        0
    });
    let height: f64 = row.number("ht").unwrap_or(15.0);
    data.put_u16((height * 20.0).round().clamp(0.0, 8191.0) as u16);
    let lines = [row.flag("thickTop", false), row.flag("thickBot", false)];
    data.put_u8(bits(&lines) as u8);
    let level = row.number("outlineLevel").unwrap_or(0_u32).min(7);
    let flags = [
        row.flag("collapsed", false),
        row.flag("hidden", false),
        row.flag("customHeight", false),
        has_style,
    ];
    data.put_u8((level | bits(&flags) << 3) as u8);
    data.put_u8(u8::from(row.flag("ph", false)));
    // Занятые столбцы: не больше одной записи на каждую тысячу.
    let mut spans: Vec<(u32, u32)> = Vec::new();
    for column in columns {
        match spans.last_mut() {
            Some((first, last)) if *first >> 10 == column >> 10 => *last = *column,
            _ => spans.push((*column, *column)),
        }
    }
    data.put_u32(spans.len() as u32);
    for (first, last) in spans {
        data.put_u32(first);
        data.put_u32(last);
    }
    data
}
