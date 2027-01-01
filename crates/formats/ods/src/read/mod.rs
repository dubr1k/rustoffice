//! Чтение книги OpenDocument.

mod draw;
mod filter;
mod look;
mod page;
mod rules;
mod sheet;
mod text;
mod validation;
mod value;

use std::collections::HashMap;

use ro_calc::{Cell, Formula, FormulaKind};
use ro_codecs::xml::NodeId;
use ro_i18n::{Language, Phrase};
use ro_ledger::{Ledger, Name};
use ro_odf::{OdfError, OdfFile, Part, Scope};

use crate::formula;

struct Reader<'a> {
    file: &'a OdfFile,
    part: &'a Part,
    ledger: Ledger,
    /// Уже прочитанные стили ячеек.
    looks: HashMap<String, usize>,
    /// Правила проверки по именам.
    validations: HashMap<String, NodeId>,
    /// Сколько дней прибавить к дате, чтобы получить число книги.
    epoch: f64,
    /// Сколько ячеек уже прочитано.
    cells: usize,
    notices: Vec<Phrase>,
}

/// Читает книгу. Замечания называют то, что не перенесено.
pub fn read(file: &OdfFile) -> Result<(Ledger, Vec<Phrase>), OdfError> {
    let part = &file.content;
    let body = part.child(part.root(), "office:body");
    let body = body.and_then(|body| part.child(body, "office:spreadsheet"));
    let body = body.ok_or(OdfError::NotOdf)?;
    let mut reader = Reader {
        file,
        part,
        ledger: Ledger {
            protection: crate::protection::book(part, body)?,
            properties: file.properties(),
            ..Ledger::default()
        },
        looks: HashMap::new(),
        validations: HashMap::new(),
        epoch: 0.0,
        cells: 0,
        notices: Vec::new(),
    };
    if file.has_macros() {
        reader.notice(Phrase::new(
            "Макросы не перенесены и не запускались",
            "Macros were not carried over and were not run",
        ));
    }
    reader.settings(body);
    let usual = reader.cell_look(Scope::Content, "Default");
    reader.ledger.looks[0] = usual;
    if let Some(list) = part.child(body, "table:content-validations") {
        for node in part.children(list, "table:content-validation") {
            if let Some(name) = part.attribute(node, "table:name") {
                reader.validations.insert(name, node);
            }
        }
    }
    for table in part.children(body, "table:table") {
        // Копии листов других книг программа хранит для своих ссылок.
        if part.child(table, "table:table-source").is_some() {
            reader.notice(Phrase::new(
                "Ссылки на другие книги не перенесены, в ячейках остались значения",
                "Links to other workbooks were not carried over, the cells keep their values",
            ));
            continue;
        }
        if part.child(table, "table:scenario").is_some() {
            reader.notice(Phrase::new(
                "Сценарии Calc перенесены отдельными листами без автоматической подстановки значений",
                "Calc scenarios were imported as separate sheets without automatic value substitution",
            ));
        }
        reader.sheet(table)?;
    }
    if reader.ledger.sheets.is_empty() {
        return Err(OdfError::NotOdf);
    }
    reader.names(body, None);
    if let Some(list) = part.child(body, "table:database-ranges") {
        reader.filters(list);
    }
    if part.child(body, "table:data-pilot-tables").is_some() {
        reader.notice(Phrase::new(
            "Сводные таблицы перенесены значениями",
            "Pivot tables were carried over as values",
        ));
    }
    reader.view();
    if reader.ledger.fit_names() {
        reader.notice(Phrase::new(
            "Имена части листов изменены: Excel таких не допускает",
            "Some sheets were renamed: Excel does not allow such names",
        ));
    }
    Ok((reader.ledger, reader.notices))
}

impl Reader<'_> {
    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    fn settings(&mut self, body: NodeId) {
        let part = self.part;
        let settings = part.child(body, "table:calculation-settings");
        let iteration = settings.and_then(|node| part.child(node, "table:iteration"));
        let get = |name: &str| part.attribute(iteration?, name);
        if get("table:status").as_deref() == Some("enable") {
            let count = get("table:steps").and_then(|own| own.parse().ok());
            let delta = get("table:maximum-difference").and_then(|own| own.parse().ok());
            self.ledger.iteration = Some((count.unwrap_or(100), delta.unwrap_or(0.001)));
        }
        let start = settings
            .and_then(|node| part.child(node, "table:null-date"))
            .and_then(|node| part.attribute(node, "table:date-value"));
        let Some(start) = start.as_deref().and_then(value::day) else {
            return;
        };
        // Начало отсчёта Excel — 30 декабря 1899 года, а в книгах Mac — 1904.
        self.ledger.is_1904 = start == ro_calc::datetime::OFFSET_1904;
        self.epoch = match self.ledger.is_1904 {
            true => -start,
            false => 0.0,
        };
    }

    /// Лист по имени.
    fn index(&self, name: &str) -> Option<usize> {
        let mut sheets = self.ledger.sheets.iter();
        sheets.position(|sheet| sheet.name == name)
    }

    /// Имена книги или одного листа.
    fn names(&mut self, node: NodeId, sheet: Option<usize>) {
        let part = self.part;
        let Some(list) = part.child(node, "table:named-expressions") else {
            return;
        };
        for node in part.elements(list) {
            let Some(name) = part.attribute(node, "table:name") else {
                continue;
            };
            let base = part.attribute(node, "table:base-cell-address");
            let base = base.as_deref().and_then(formula::address::cell);
            let base = base.map_or_else(Cell::default, |(_, cell)| cell);
            let source = match part.name(node).1 {
                "named-range" => part
                    .attribute(node, "table:cell-range-address")
                    .map(|address| format!("[{address}]")),
                _ => part.attribute(node, "table:expression"),
            };
            let text = source
                .as_deref()
                .and_then(|source| formula::condition(source, base, Cell::default()));
            let formula = text.and_then(|text| {
                let kind = FormulaKind::Dynamic;
                Formula::parse(&text, Language::English, kind, Cell::default()).ok()
            });
            match formula {
                Some(formula) => self.ledger.names.push(Name {
                    name,
                    sheet,
                    formula: formula.into(),
                    is_hidden: false,
                }),
                None => self.notice(Phrase::new(
                    "Часть имён не перенесена: их формулы не удалось прочитать",
                    "Some names were not carried over: their formulas could not be read",
                )),
            }
        }
    }

    /// Открытый лист, масштаб, сетка и закреплённые области.
    fn view(&mut self) {
        let file = self.file;
        const VIEW: &str = "ooo:view-settings";
        let active = file.setting(&[VIEW, "Views", ""], "ActiveTable");
        let active = active.and_then(|name| self.index(&name));
        self.ledger.active = active.unwrap_or(0);
        for sheet in &mut self.ledger.sheets {
            let get = |name: &str| {
                let path = [VIEW, "Views", "", "Tables", &sheet.name];
                file.setting(&path, name)
            };
            let number = |name: &str| get(name)?.parse::<u32>().ok();
            let frozen = |mode: &str, place: &str| match number(mode) {
                Some(2) => number(place).unwrap_or(0),
                _ => 0,
            };
            sheet.frozen = Cell::new(
                frozen("VerticalSplitMode", "VerticalSplitPosition").min(ro_calc::MAX_ROWS - 1),
                frozen("HorizontalSplitMode", "HorizontalSplitPosition")
                    .min(ro_calc::MAX_COLUMNS - 1),
            );
            sheet.zoom = number("ZoomValue").filter(|zoom| *zoom != 100);
            sheet.hides_grid = get("ShowGrid").as_deref() == Some("false");
        }
    }
}
