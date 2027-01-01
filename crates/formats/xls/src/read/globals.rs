//! Общие сведения книги: шрифты, форматы, строки, имена и список листов.

use std::collections::{HashMap, HashSet};

use ro_calc::syntax::{Axis, Expr};
use ro_calc::{Cell, Formula, FormulaKind, MAX_COLUMNS, MAX_ROWS, Range};
use ro_codecs::bytes::Bytes;
use ro_i18n::Language;
use ro_ledger::{Font, Ledger, Look, Name, Sheet};
use ro_odraw::Store;
use ro_sheets::SheetVisibility;

use crate::links::Links;
use crate::look::{self, Raw};
use crate::lost::{Loss, Lost};
use crate::palette::Palette;
use crate::record::{Record, Records};
use crate::text::{self, Rich, Spread};
use crate::{XlsError, ids};

/// Вид листа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    Cells,
    Chart,
    /// Макросы Excel 4.0 и диалоги Excel 5.0.
    Macros,
}

/// Лист из списка книги.
#[derive(Debug, Clone)]
pub struct Bound {
    pub name: String,
    pub place: usize,
    pub visibility: SheetVisibility,
    pub kind: SheetKind,
}

/// Имя, которое Excel завёл для себя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    PrintArea,
    PrintTitles,
    Filter,
}

struct Raws {
    name: String,
    /// Номер листа с единицы. Ноль — имя всей книги.
    sheet: usize,
    is_hidden: bool,
    is_macro: bool,
    service: Option<Option<Service>>,
    tokens: Vec<u8>,
    extra: Vec<u8>,
}

#[derive(Default)]
pub struct Globals {
    pub palette: Palette,
    pub fonts: Vec<Font>,
    pub strings: Vec<Rich>,
    /// Оформления ячеек по номерам.
    pub looks: Vec<usize>,
    /// Ширина цифры шрифта книги в точках.
    pub digit: f64,
    pub links: Links,
    pub sheets: Vec<Bound>,
    pub store: Store,
    /// Области печати, заголовки и фильтры по номеру листа.
    pub services: Vec<(Service, usize, Vec<Range>)>,
    pub active: usize,
    /// Страна, по которой в сценариях записан десятичный разделитель.
    pub country: u16,
    codes: HashMap<u16, String>,
    raws: Vec<Raw>,
    names: Vec<Raws>,
}

const BUILTIN: [&str; 14] = [
    "Consolidate_Area",
    "Auto_Open",
    "Auto_Close",
    "Extract",
    "Database",
    "Criteria",
    "Print_Area",
    "Print_Titles",
    "Recorder",
    "Data_Form",
    "Auto_Activate",
    "Auto_Deactivate",
    "Sheet_Title",
    "_FilterDatabase",
];

impl Globals {
    /// Читает записи до первого листа.
    pub fn read(stream: &[u8], ledger: &mut Ledger, lost: &mut Lost) -> Result<Self, XlsError> {
        let mut globals = Self {
            codes: ro_xlsx::BUILTIN_FORMATS
                .iter()
                .map(|(id, code)| (*id as u16, (*code).to_owned()))
                .collect(),
            ..Self::default()
        };
        // Палитра записана после шрифтов и форматов, которые на неё ссылаются.
        for record in Records::new(stream, 0) {
            match record.id {
                ids::PALETTE => {
                    globals.palette.record(record.input());
                }
                ids::THEME => {
                    let mut input = record.input();
                    globals.palette.has_own_theme =
                        input.skip(12).and_then(|()| input.u32()) == Some(0);
                }
                ids::EOF => break,
                _ => {}
            }
        }
        let mut is_whole = false;
        let mut protection = crate::protection::Reader::default();
        for record in Records::new(stream, 0) {
            if record.id == ids::EOF {
                is_whole = true;
                break;
            }
            if !protection.record(&record)? && globals.record(&record, ledger, lost).is_none() {
                lost.add(Loss::Damaged);
            }
        }
        if !is_whole || globals.sheets.is_empty() {
            return Err(XlsError::NotXls);
        }
        ledger.protection = protection.book();
        globals.free_addresses();
        globals.styles(ledger);
        Ok(globals)
    }

    fn record(&mut self, record: &Record, ledger: &mut Ledger, lost: &mut Lost) -> Option<()> {
        let mut input = record.input();
        match record.id {
            ids::DATE_MODE => ledger.is_1904 = input.u16()? == 1,
            ids::COUNTRY => {
                input.skip(2)?;
                self.country = input.u16()?;
            }
            ids::FONT => self.fonts.push(look::font(input, &self.palette)?),
            ids::FORMAT => {
                let id = input.u16()?;
                self.codes.insert(id, text::long(&mut input)?);
            }
            ids::XF => self.raws.push(look::raw(input, &self.palette)?),
            ids::XF_EXT => {
                input.skip(14)?;
                let index = usize::from(input.u16()?);
                input.skip(2)?;
                let raw = self.raws.get_mut(index)?;
                raw.extend(input, &self.palette)?;
            }
            ids::BOUND_SHEET => {
                let place = input.u32()? as usize;
                let [state, kind] = input.array()?;
                self.sheets.push(Bound {
                    name: text::short(&mut input)?,
                    place,
                    visibility: match state & 3 {
                        0 => SheetVisibility::Visible,
                        1 => SheetVisibility::Hidden,
                        _ => SheetVisibility::VeryHidden,
                    },
                    kind: match kind {
                        0 => SheetKind::Cells,
                        2 => SheetKind::Chart,
                        _ => SheetKind::Macros,
                    },
                });
                let name = self.sheets.last()?.name.clone();
                self.links.sheets.push(name);
            }
            ids::WINDOW1 => {
                input.skip(10)?;
                self.active = usize::from(input.u16()?);
            }
            ids::SUPBOOK => self.links.book(input)?,
            ids::EXTERNNAME => self.links.outer(input)?,
            ids::EXTERNSHEET => self.links.sheets(input)?,
            ids::LBL => self.name(input)?,
            ids::SST => {
                input.skip(4)?;
                let count = input.u32()? as usize;
                let mut spread = Spread::new(record, 8);
                for _ in 0..count {
                    let Some(rich) = spread.rich() else {
                        lost.add(Loss::Damaged);
                        break;
                    };
                    self.strings.push(rich);
                }
            }
            ids::DRAWING_GROUP => self.store = Store::read(&record.data, &[]),
            ids::WINDOW_PROTECT | ids::SHARED_PROTECT if input.u16()? != 0 => {
                lost.add(Loss::Protection)
            }
            _ => {}
        }
        Some(())
    }

    fn name(&mut self, mut input: Bytes) -> Option<()> {
        let flags = input.u16()?;
        input.skip(1)?;
        let count = usize::from(input.u8()?);
        let size = usize::from(input.u16()?);
        input.skip(2)?;
        let sheet = usize::from(input.u16()?);
        input.skip(4)?;
        let mut name = text::plain(&mut input, count)?;
        let mut service = None;
        if flags & 0x20 != 0 {
            let index = name.chars().next().map_or(usize::MAX, |sign| sign as usize);
            service = Some(match index {
                6 => Some(Service::PrintArea),
                7 => Some(Service::PrintTitles),
                13 => Some(Service::Filter),
                _ => None,
            });
            if let Some(known) = BUILTIN.get(index) {
                name = format!("_xlnm.{known}");
            }
        }
        // Номер имени нужен формулам, даже если само имя не читается.
        self.links.names.push(name.clone());
        self.links.scopes.push(sheet);
        let tokens = input.take(size)?.to_vec();
        self.names.push(Raws {
            name,
            sheet,
            is_hidden: flags & 1 != 0,
            is_macro: flags & 0x0E != 0,
            service,
            tokens,
            extra: input.rest().to_vec(),
        });
        Some(())
    }

    /// Шрифт по номеру: четвёртого в книгах не бывает.
    pub fn font(&self, index: u16) -> Option<&Font> {
        let index = usize::from(index);
        self.fonts.get(if index > 4 { index - 1 } else { index })
    }

    pub fn code(&self, index: u16) -> Option<&String> {
        self.codes.get(&index)
    }

    /// Номер оформления в общей модели.
    pub fn look(&self, index: u16) -> usize {
        self.looks.get(usize::from(index)).copied().unwrap_or(0)
    }

    fn styles(&mut self, ledger: &mut Ledger) {
        let raws = std::mem::take(&mut self.raws);
        let looks: Vec<Look> = raws
            .into_iter()
            .map(|raw| {
                let (font, code) = (self.font(raw.font), self.codes.get(&raw.format));
                raw.finish(font, code)
            })
            .collect();
        // Обычное оформление ячеек стоит пятнадцатым.
        if let Some(usual) = looks.get(15) {
            ledger.looks[0] = usual.clone();
        }
        self.digit = ledger.digit();
        self.looks = looks.into_iter().map(|look| ledger.look(look)).collect();
    }

    /// В старой книге 256 столбцов, поэтому имя `On2` или `TAX2010` было
    /// допустимым. Теперь это адрес ячейки: Excel ставит перед таким именем
    /// подчёркивание, иначе формула сошлётся на другое место.
    fn free_addresses(&mut self) {
        let mut taken: HashSet<String> = self.names.iter().map(|raw| lower(&raw.name)).collect();
        for (raw, known) in self.names.iter_mut().zip(&mut self.links.names) {
            if raw.is_macro || raw.service.is_some() || !is_address(&raw.name) {
                continue;
            }
            let mut name = format!("_{}", raw.name);
            while !taken.insert(lower(&name)) {
                name.insert(0, '_');
            }
            raw.name.clone_from(&name);
            *known = name;
        }
    }

    /// Имена книги. `places` — номера листов общей модели по порядку книги.
    pub fn finish_names(&mut self, places: &[Option<usize>], ledger: &mut Ledger, lost: &mut Lost) {
        for raw in std::mem::take(&mut self.names) {
            // Новые функции записаны скрытыми именами с приставкой.
            if raw.is_macro || raw.name.starts_with("_xl") && raw.service.is_none() {
                continue;
            }
            let sheet = raw.sheet.checked_sub(1);
            let place = sheet.and_then(|index| places.get(index).copied().flatten());
            if sheet.is_some() && place.is_none() {
                continue;
            }
            let read = self
                .links
                .tokens(&raw.tokens, &raw.extra, Cell::default(), true);
            if let Some(service) = raw.service {
                let text = read.text();
                if let Some(((service, place), text)) = service.zip(place).zip(text) {
                    self.services.push((service, place, areas(&text)));
                }
                continue;
            }
            let formula = read.text().and_then(|text| {
                let kind = FormulaKind::Dynamic;
                Formula::parse(&text, Language::English, kind, Cell::default()).ok()
            });
            match formula {
                Some(formula) => ledger.names.push(Name {
                    name: raw.name,
                    sheet: place,
                    formula: formula.into(),
                    is_hidden: raw.is_hidden,
                }),
                None => lost.add(Loss::Name),
            }
        }
    }

    /// Области служебного имени на этом листе.
    pub fn service(&self, service: Service, sheet: usize) -> Vec<Range> {
        let mut all = self.services.iter();
        all.find(|(own, place, _)| (*own, *place) == (service, sheet))
            .map(|(.., ranges)| ranges.clone())
            .unwrap_or_default()
    }

    /// Пустой лист общей модели.
    pub fn sheet(bound: &Bound) -> Sheet {
        Sheet {
            name: bound.name.clone(),
            visibility: bound.visibility,
            ..Sheet::default()
        }
    }
}

fn lower(name: &str) -> String {
    name.to_lowercase()
}

/// Читается ли имя как адрес ячейки.
fn is_address(name: &str) -> bool {
    let kind = FormulaKind::Dynamic;
    Formula::parse(name, Language::English, kind, Cell::default())
        .is_ok_and(|formula| matches!(&*formula.expr, Expr::Reference(_)))
}

/// Области из формулы служебного имени: `Лист!$A$1:$C$9,Лист!$E$1:$E$9`.
fn areas(text: &str) -> Vec<Range> {
    let kind = FormulaKind::Dynamic;
    let Ok(formula) = Formula::parse(text, Language::English, kind, Cell::default()) else {
        return Vec::new();
    };
    let mut output = Vec::new();
    formula.expr.visit(&mut |node| {
        if let Expr::Reference(reference) = node {
            let end = reference.end.unwrap_or(reference.start);
            let low = |axis: Option<Axis>| axis.map_or(0, |axis| axis.index);
            let high = |axis: Option<Axis>, limit: u32| axis.map_or(limit - 1, |axis| axis.index);
            output.push(Range::new(
                Cell::new(low(reference.start.row), low(reference.start.column)),
                Cell::new(high(end.row, MAX_ROWS), high(end.column, MAX_COLUMNS)),
            ));
        }
    });
    output
}
