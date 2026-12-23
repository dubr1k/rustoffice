//! Книга, в которую записываются формулы: листы, имена и функции надстроек.

use ro_calc::syntax::{SheetSpec, StructuredRef};
use ro_calc::{Cell, Range};
use ro_codecs::bytes::Put;
use ro_i18n::Language;
use ro_ptg::{Encoded, Kind, Layout, Listed, NameLink, Registry, Target};

use super::loss::{Loss, Losses};
use super::stream::Stream;
use super::text;
use crate::ids;

/// Номера имён, которые Excel завёл для себя.
pub const PRINT_AREA: u8 = 6;
pub const PRINT_TITLES: u8 = 7;
pub const FILTER: u8 = 13;

/// Ссылка не на лист, а на всю книгу.
const WHOLE_BOOK: i16 = -2;
/// Токены ошибок: имя неизвестно и ссылка потеряна.
const NO_NAME: [u8; 2] = [0x1C, 0x1D];
pub const NO_REFERENCE: [u8; 2] = [0x1C, 0x17];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Origin {
    /// Имя книги с формулой.
    Defined(Encoded),
    /// Область печати, заголовки и автофильтр.
    Service(u8, Vec<u8>),
    /// Функция, появившаяся после Excel 2003.
    Future,
    /// Функция макроса или неизвестное имя.
    Unknown,
}

#[derive(Debug, Clone)]
struct Name {
    name: String,
    sheet: Option<usize>,
    is_hidden: bool,
    origin: Origin,
}

#[derive(Debug, Default)]
pub struct Links {
    pub sheets: Vec<String>,
    names: Vec<Name>,
    addins: Vec<String>,
    links: Vec<(u16, i16, i16)>,
    /// Лист, для которого записывается формула.
    pub sheet: Option<usize>,
}

fn same(own: &str, other: &str) -> bool {
    own.to_lowercase() == other.to_lowercase()
}

impl Links {
    /// Записывает формулу. `None`, если старая книга её не выражает.
    pub fn encode(&mut self, text: &str, kind: Kind, origin: Cell) -> Option<Encoded> {
        Target {
            layout: Layout::Biff8,
            registry: self,
            kind,
            origin,
        }
        .write(text)
    }

    /// Заводит имя без формулы: на него уже можно ссылаться.
    pub fn define(&mut self, name: &str, sheet: Option<usize>, is_hidden: bool) -> usize {
        self.names.push(Name {
            name: name.to_owned(),
            sheet,
            is_hidden,
            origin: Origin::Defined(Encoded {
                tokens: NO_REFERENCE.to_vec(),
                extra: Vec::new(),
            }),
        });
        self.names.len() - 1
    }

    pub fn set_formula(&mut self, index: usize, formula: Encoded) {
        if let Some(name) = self.names.get_mut(index) {
            name.origin = Origin::Defined(formula);
        }
    }

    /// Служебное имя листа с перечнем областей.
    pub fn service(&mut self, kind: u8, sheet: usize, ranges: &[Range]) {
        let Some(link) = self.index(0, sheet as i16, sheet as i16) else {
            return;
        };
        let mut tokens = Vec::new();
        for (index, range) in ranges.iter().enumerate() {
            tokens.put_u8(0x3B);
            tokens.put_u16(link);
            tokens.put_u16(range.start.row as u16);
            tokens.put_u16(range.end.row as u16);
            tokens.put_u16(range.start.column as u16);
            tokens.put_u16(range.end.column as u16);
            if index > 0 {
                tokens.put_u8(0x10);
            }
        }
        if ranges.len() > 1 {
            let mut whole = vec![0x29];
            whole.put_u16(tokens.len() as u16);
            whole.put(&tokens);
            tokens = whole;
        }
        self.names.push(Name {
            name: String::new(),
            sheet: Some(sheet),
            is_hidden: kind == FILTER,
            origin: Origin::Service(kind, tokens),
        });
    }

    fn index(&mut self, support: u16, first: i16, last: i16) -> Option<u16> {
        let link = (support, first, last);
        let known = self.links.iter().position(|own| *own == link);
        let index = known.unwrap_or_else(|| {
            self.links.push(link);
            self.links.len() - 1
        });
        u16::try_from(index).ok()
    }

    fn own_name(&self, sheet: Option<usize>, name: &str) -> Option<u32> {
        let find = |scope: Option<usize>| {
            let mut names = self.names.iter();
            names.position(|own| own.sheet == scope && same(&own.name, name))
        };
        let own = sheet.and_then(|sheet| find(Some(sheet)));
        Some(own.or_else(|| find(None))? as u32 + 1)
    }

    fn add(&mut self, name: &str, origin: Origin) -> u32 {
        self.names.push(Name {
            name: name.to_owned(),
            sheet: None,
            is_hidden: true,
            origin,
        });
        self.names.len() as u32
    }

    /// Сама книга, функции надстроек, таблица ссылок и имена.
    pub fn put(&self, output: &mut Stream, language: Language, losses: &mut Losses) {
        let mut own = Vec::new();
        own.put_u16(self.sheets.len() as u16);
        own.put_u16(0x0401);
        output.put(ids::SUPBOOK, &own);
        if !self.addins.is_empty() {
            output.put(ids::SUPBOOK, &[1, 0, 0x01, 0x3A]);
            for name in &self.addins {
                let mut data = vec![0; 6];
                let mut stored = name.as_str();
                if language == Language::Russian
                    && ro_ptg::is_toolpak(name)
                    && let Some(entry) = ro_calc::catalog::find(name)
                {
                    stored = entry.russian;
                    losses.add(Loss::LocalizedAddins);
                }
                text::short(stored, &mut data);
                data.put_u16(NO_REFERENCE.len() as u16);
                data.put(&NO_REFERENCE);
                output.put(ids::EXTERNNAME, &data);
            }
        }
        let mut data = Vec::new();
        data.put_u16(self.links.len() as u16);
        for (support, first, last) in &self.links {
            data.put_u16(*support);
            data.put(&first.to_le_bytes());
            data.put(&last.to_le_bytes());
        }
        output.put(ids::EXTERNSHEET, &data);
        for name in &self.names {
            output.put(ids::LBL, &name.data());
        }
    }
}

impl Name {
    fn data(&self) -> Vec<u8> {
        let (kind, tokens, extra): (u16, &[u8], &[u8]) = match &self.origin {
            Origin::Defined(formula) => (0, &formula.tokens, &formula.extra),
            Origin::Service(_, tokens) => (0x20, tokens, &[]),
            Origin::Future => (0x0A, &NO_NAME, &[]),
            Origin::Unknown => (0x0E, &NO_NAME, &[]),
        };
        let units = match &self.origin {
            Origin::Service(kind, _) => vec![u16::from(*kind)],
            _ => text::units(&self.name, 255),
        };
        let mut data = Vec::new();
        data.put_u16(kind | u16::from(self.is_hidden));
        data.put(&[0, units.len() as u8]);
        data.put_u16(tokens.len() as u16);
        data.put_u16(0);
        data.put_u16(self.sheet.map_or(0, |sheet| sheet as u16 + 1));
        data.put(&[0; 4]);
        text::plain(&units, &mut data);
        data.put(tokens);
        data.put(extra);
        data
    }
}

impl Registry for Links {
    fn link(&mut self, spec: &SheetSpec) -> Option<u16> {
        // Других книг в описании для обмена нет.
        if spec.book.is_some() {
            return None;
        }
        let find = |name: &str| self.sheets.iter().position(|own| same(own, name));
        let first = find(&spec.first)?;
        let last = match &spec.last {
            Some(name) => find(name)?,
            None => first,
        };
        let (first, last) = (first.min(last), first.max(last));
        self.index(0, i16::try_from(first).ok()?, i16::try_from(last).ok()?)
    }

    fn name(&mut self, sheets: Option<&SheetSpec>, name: &str) -> Option<NameLink> {
        let Some(spec) = sheets else {
            let known = self.own_name(self.sheet, name);
            let index = known.unwrap_or_else(|| self.add(name, Origin::Unknown));
            return Some(NameLink::Own(index));
        };
        if spec.book.is_some() {
            return None;
        }
        let sheet = self.sheets.iter().position(|own| same(own, &spec.first))?;
        let index = self.own_name(Some(sheet), name)?;
        let place = i16::try_from(sheet).ok()?;
        Some(NameLink::Outer(self.index(0, place, place)?, index))
    }

    fn function(&mut self, name: &str) -> Option<NameLink> {
        if let Some(name) = name.strip_prefix("_xll.") {
            let known = self.addins.iter().position(|own| same(own, name));
            let index = known.unwrap_or_else(|| {
                self.addins.push(name.to_owned());
                self.addins.len() - 1
            });
            let link = self.index(1, WHOLE_BOOK, WHOLE_BOOK)?;
            return Some(NameLink::Outer(link, index as u32 + 1));
        }
        let origin = match name.starts_with("_xl") {
            true => Origin::Future,
            false => Origin::Unknown,
        };
        let known = self.own_name(self.sheet, name);
        let index = known.unwrap_or_else(|| self.add(name, origin));
        Some(NameLink::Own(index))
    }

    fn table(&mut self, _: &StructuredRef) -> Option<Listed> {
        None
    }
}
