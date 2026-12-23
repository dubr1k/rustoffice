//! Книга, в которую записываются формулы: номера листов, имён и таблиц.
//!
//! Главная часть записывается последней. К этому времени известны все
//! ссылки и имена новых функций, которые понадобились формулам.

use std::collections::HashMap;

use ro_calc::syntax::{SheetSpec, StructuredRef};
use ro_calc::{Cell, Range};
use ro_codecs::bytes::Put;
use ro_ptg::{Encoded, Kind, Layout, Listed, NameLink, Registry, Target};

use crate::context::Outer;
use crate::ids;
use crate::record::{PutFields, put};

const WHOLE_BOOK: i32 = -2;

/// Имя, которого нет среди имён книги: новая функция, функция макроса или
/// имя без определения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Определённое имя, номер по порядку в файле.
    Defined(usize),
    /// Функция, появившаяся после Excel 2007.
    Future,
    /// Функция макроса или неизвестное имя.
    Unknown,
}

#[derive(Debug, Clone)]
pub struct Name {
    pub name: String,
    pub sheet: Option<usize>,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
struct Table {
    sheet: usize,
    id: u32,
    range: Range,
    columns: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Links {
    pub sheets: Vec<String>,
    pub names: Vec<Name>,
    /// Связи внешних книг и их содержимое.
    pub outer: Vec<(String, Outer)>,
    tables: HashMap<String, Table>,
    addins: Vec<String>,
    links: Vec<(u32, i32, i32)>,
    /// Лист и ячейка, для которых записывается формула.
    pub sheet: Option<usize>,
    pub cell: Option<Cell>,
}

fn same(own: &str, other: &str) -> bool {
    own.to_lowercase() == other.to_lowercase()
}

impl Links {
    pub fn add_table(&mut self, sheet: usize, id: u32, range: Range, names: Vec<String>) {
        let mut names = names.into_iter();
        let name = names.next().unwrap_or_default().to_lowercase();
        let table = Table {
            sheet,
            id,
            range,
            columns: names.collect(),
        };
        self.tables.insert(name, table);
    }

    /// Записывает формулу. `None`, если двоичная запись её не выражает.
    pub fn encode(&mut self, text: &str, kind: Kind, origin: Cell) -> Option<Encoded> {
        // Имена, добавленные ради неудачной формулы, остаются без вреда.
        Target {
            layout: Layout::Biff12,
            registry: self,
            kind,
            origin,
        }
        .write(text)
    }

    /// Внешние книги идут в файле после самой книги, надстройки последними.
    fn index(&mut self, support: usize, first: i32, last: i32) -> Option<u16> {
        let link = (support as u32, first, last);
        let known = self.links.iter().position(|own| *own == link);
        let index = known.unwrap_or_else(|| {
            self.links.push(link);
            self.links.len() - 1
        });
        u16::try_from(index).ok()
    }

    /// Номер внешней книги с нуля.
    fn book(&self, spec: &SheetSpec) -> Option<usize> {
        let number: usize = spec.book.as_deref()?.parse().ok()?;
        number.checked_sub(1).filter(|at| *at < self.outer.len())
    }

    fn own_name(&mut self, sheet: Option<usize>, name: &str) -> Option<u32> {
        let find = |scope: Option<usize>| {
            let mut names = self.names.iter();
            names.position(|own| own.sheet == scope && same(&own.name, name))
        };
        let index = sheet
            .and_then(|sheet| find(Some(sheet)))
            .or_else(|| find(None))?;
        Some(index as u32 + 1)
    }

    fn add_name(&mut self, name: &str, origin: Origin) -> u32 {
        self.names.push(Name {
            name: name.to_owned(),
            sheet: None,
            origin,
        });
        self.names.len() as u32
    }

    /// Записи о внешних книгах и таблица ссылок. `relation` даёт связь
    /// внешней книги по её номеру.
    pub fn put(&self, output: &mut Vec<u8>) {
        if self.links.is_empty() && self.outer.is_empty() {
            return;
        }
        put(output, ids::BEGIN_EXTERNALS, &[]);
        put(output, ids::EXTERNAL_SELF, &[]);
        for (relation, _) in &self.outer {
            let mut data = Vec::new();
            data.put_string(relation);
            put(output, ids::EXTERNAL_BOOK, &data);
        }
        if !self.addins.is_empty() {
            put(output, ids::EXTERNAL_ADDIN, &[]);
            for name in &self.addins {
                let mut data = Vec::new();
                data.put_string(name);
                put(output, ids::PLACEHOLDER_NAME, &data);
            }
        }
        let mut data = Vec::new();
        data.put_u32(self.links.len() as u32);
        for (support, first, last) in &self.links {
            data.put_u32(*support);
            data.put_i32(*first);
            data.put_i32(*last);
        }
        put(output, ids::SHEET_LINKS, &data);
        put(output, ids::END_EXTERNALS, &[]);
    }
}

impl Registry for Links {
    fn link(&mut self, spec: &SheetSpec) -> Option<u16> {
        let (support, sheets) = match spec.book {
            None => (0, &self.sheets),
            Some(_) => {
                let book = self.book(spec)?;
                (book + 1, &self.outer[book].1.sheets)
            }
        };
        let find = |name: &str| sheets.iter().position(|own| same(own, name));
        let first = find(&spec.first)?;
        let last = match &spec.last {
            Some(name) => find(name)?,
            None => first,
        };
        let (first, last) = (first.min(last), first.max(last));
        self.index(support, first as i32, last as i32)
    }

    fn name(&mut self, sheets: Option<&SheetSpec>, name: &str) -> Option<NameLink> {
        let Some(spec) = sheets else {
            let known = self.own_name(self.sheet, name);
            let index = known.unwrap_or_else(|| self.add_name(name, Origin::Unknown));
            return Some(NameLink::Own(index));
        };
        if spec.book.is_none() {
            let sheet = self.sheets.iter().position(|own| same(own, &spec.first))?;
            let index = self.own_name(Some(sheet), name)?;
            let link = self.index(0, sheet as i32, sheet as i32)?;
            return Some(NameLink::Outer(link, index));
        }
        let book = self.book(spec)?;
        let outer = &self.outer[book].1;
        let sheet = if spec.first.is_empty() {
            None
        } else {
            let index = outer.sheets.iter().position(|own| same(own, &spec.first))?;
            Some(index)
        };
        let mut names = outer.names.iter();
        let index = names.position(|(scope, own)| *scope == sheet && same(own, name))?;
        let place = sheet.map_or(WHOLE_BOOK, |sheet| sheet as i32);
        let link = self.index(book + 1, place, place)?;
        Some(NameLink::Outer(link, index as u32 + 1))
    }

    fn function(&mut self, name: &str) -> Option<NameLink> {
        if let Some(name) = name.strip_prefix("_xll.") {
            let known = self.addins.iter().position(|own| same(own, name));
            let index = known.unwrap_or_else(|| {
                self.addins.push(name.to_owned());
                self.addins.len() - 1
            });
            let link = self.index(self.outer.len() + 1, WHOLE_BOOK, WHOLE_BOOK)?;
            return Some(NameLink::Outer(link, index as u32 + 1));
        }
        let origin = if name.starts_with("_xl") {
            Origin::Future
        } else {
            Origin::Unknown
        };
        let known = self.own_name(self.sheet, name);
        let index = known.unwrap_or_else(|| self.add_name(name, origin));
        Some(NameLink::Own(index))
    }

    fn table(&mut self, reference: &StructuredRef) -> Option<Listed> {
        let table = match &reference.table {
            Some(name) => self.tables.get(&name.to_lowercase())?,
            None => {
                let (sheet, cell) = self.sheet.zip(self.cell)?;
                let mut tables = self.tables.values();
                tables.find(|table| table.sheet == sheet && table.range.contains(cell))?
            }
        };
        let find = |name: &str| {
            let position = table.columns.iter().position(|own| same(own, name))?;
            u16::try_from(position).ok()
        };
        let columns = match &reference.columns {
            None => None,
            Some((first, last)) => {
                let first = find(first)?;
                let last = match last {
                    Some(last) => find(last)?,
                    None => first,
                };
                Some((first.min(last), first.max(last)))
            }
        };
        let (sheet, id) = (table.sheet as i32, table.id);
        Some(Listed {
            link: self.index(0, sheet, sheet)?,
            id,
            columns,
        })
    }
}
