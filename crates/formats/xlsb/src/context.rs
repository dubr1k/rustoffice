//! Книга глазами читаемой формулы: листы, имена, таблицы и внешние книги.

use std::collections::HashMap;

use ro_calc::Cell;
use ro_calc::syntax::SheetSpec;
use ro_codecs::bytes::Bytes;
use ro_ptg::{Body, Layout, Names, Source, TableNames};

use crate::ids;
use crate::record::{Fields, Record};

/// Ссылка на всю книгу, а не на лист.
const WHOLE_BOOK: i32 = -2;

/// Приставка служебных имён: область печати, заголовки, фильтр.
pub const BUILTIN: &str = "_xlnm.";

/// Внешняя книга: листы и имена вместе с номером листа, которому они
/// принадлежат.
#[derive(Debug, Clone, Default)]
pub struct Outer {
    pub sheets: Vec<String>,
    pub names: Vec<(Option<usize>, String)>,
}

#[derive(Debug, Clone)]
enum Support {
    /// Сама книга.
    Own,
    /// Лист, на котором стоит формула. Такие ссылки программа не читает.
    Same,
    /// Функции надстроек.
    Addin(Vec<String>),
    /// Номер внешней книги с нуля.
    Outer(usize),
}

#[derive(Debug, Default)]
pub struct Context {
    pub sheets: Vec<String>,
    supports: Vec<Support>,
    links: Vec<(u32, i32, i32)>,
    /// Имена книги по порядку записи.
    pub names: Vec<String>,
    pub tables: HashMap<u32, TableNames>,
    /// Связи внешних книг по порядку и их содержимое.
    pub outer: Vec<(String, Outer)>,
}

impl Context {
    /// Разбирает запись о листах, внешних книгах и ссылках.
    pub fn record(&mut self, record: Record) {
        let mut input = record.data;
        match record.id {
            ids::SHEET_ENTRY => {
                let name = input.skip(8).and_then(|()| {
                    input.maybe_string()?;
                    input.string()
                });
                self.sheets.push(name.unwrap_or_default());
            }
            ids::EXTERNAL_BOOK => {
                self.supports.push(Support::Outer(self.outer.len()));
                let relation = input.string().unwrap_or_default();
                self.outer.push((relation, Outer::default()));
            }
            ids::EXTERNAL_SELF => self.supports.push(Support::Own),
            ids::EXTERNAL_SAME => self.supports.push(Support::Same),
            ids::EXTERNAL_ADDIN => self.supports.push(Support::Addin(Vec::new())),
            ids::PLACEHOLDER_NAME => {
                if let Some(Support::Addin(names)) = self.supports.last_mut() {
                    names.push(input.string().unwrap_or_default());
                }
            }
            ids::SHEET_LINKS => self.links = links(input).unwrap_or_default(),
            ids::NAME => self.names.push(name(input).unwrap_or_default()),
            _ => {}
        }
    }

    fn support(&self, link: u16) -> Option<(&Support, i32, i32)> {
        let (support, first, last) = self.links.get(usize::from(link))?;
        let support = self.supports.get(*support as usize)?;
        Some((support, *first, *last))
    }

    /// Формула ячейки, правила или имени: длина, токены и дополнительные
    /// данные.
    pub fn formula(&self, input: &mut Bytes, origin: Cell, is_name: bool) -> Formula {
        let Some((tokens, extra)) = parts(input) else {
            return Formula::Unknown;
        };
        self.tokens(tokens, extra, origin, is_name)
    }

    pub fn tokens(&self, tokens: &[u8], extra: &[u8], origin: Cell, is_name: bool) -> Formula {
        if tokens.is_empty() {
            return Formula::Missing;
        }
        let source = Source {
            layout: Layout::Biff12,
            names: self,
            origin,
            is_name,
        };
        match source.read(tokens, extra) {
            Some(Body::Text(text)) => Formula::Text(text),
            Some(Body::Member(cell)) => Formula::Member(cell),
            // Таблица данных записана отдельной записью рядом с ячейкой.
            Some(Body::DataTable(_)) => Formula::Missing,
            None => Formula::Unknown,
        }
    }
}

/// Имя книги. Служебные имена XLSX отмечает приставкой.
pub fn name(mut input: Bytes) -> Option<String> {
    let flags = input.u32()?;
    input.skip(5)?;
    let name = input.string()?;
    let is_builtin = flags & 0x20 != 0 && !name.starts_with(BUILTIN);
    Some(if is_builtin {
        format!("{BUILTIN}{name}")
    } else {
        name
    })
}

/// Прочитанная формула.
#[derive(Debug, Clone, PartialEq)]
pub enum Formula {
    Text(String),
    /// Ячейка общей формулы или массива.
    Member(Cell),
    Missing,
    /// Формула записана так, что программа её не понимает.
    Unknown,
}

impl Formula {
    pub fn text(self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// Токены формулы и дополнительные данные.
pub fn parts<'a>(input: &mut Bytes<'a>) -> Option<(&'a [u8], &'a [u8])> {
    let size = input.u32()?;
    let tokens = input.take(size as usize)?;
    let size = input.u32()?;
    Some((tokens, input.take(size as usize)?))
}

fn links(mut input: Bytes) -> Option<Vec<(u32, i32, i32)>> {
    let count = input.u32()?;
    (0..count)
        .map(|_| Some((input.u32()?, input.i32()?, input.i32()?)))
        .collect()
}

impl Names for Context {
    fn sheets(&self, link: u16) -> Option<Option<SheetSpec>> {
        let (support, first, last) = self.support(link)?;
        let (book, sheets) = match support {
            Support::Own => (None, &self.sheets),
            Support::Outer(index) => {
                let (_, outer) = self.outer.get(*index)?;
                (Some((index + 1).to_string()), &outer.sheets)
            }
            Support::Same | Support::Addin(_) => return None,
        };
        if first == WHOLE_BOOK {
            return None;
        }
        let name = |index: i32| sheets.get(usize::try_from(index).ok()?).cloned();
        let Some((start, end)) = name(first).zip(name(last)) else {
            return Some(None);
        };
        Some(Some(SheetSpec {
            book,
            first: start,
            last: (first != last).then_some(end),
        }))
    }

    fn name(&self, index: u32) -> Option<(Option<SheetSpec>, String)> {
        let index = (index as usize).checked_sub(1)?;
        Some((None, self.names.get(index)?.clone()))
    }

    fn outer_name(&self, link: u16, index: u32) -> Option<(Option<SheetSpec>, String)> {
        let (support, first, _) = self.support(link)?;
        let at = (index as usize).checked_sub(1)?;
        match support {
            Support::Own => {
                let name = self.names.get(at)?.clone();
                let sheet = usize::try_from(first).ok();
                let sheet = sheet.and_then(|index| self.sheets.get(index));
                let spec = sheet.map(|sheet| SheetSpec {
                    book: None,
                    first: sheet.clone(),
                    last: None,
                });
                Some((spec, name))
            }
            Support::Addin(names) => Some((None, format!("_xll.{}", names.get(at)?))),
            Support::Outer(number) => {
                let (_, outer) = self.outer.get(*number)?;
                let (sheet, name) = outer.names.get(at)?;
                let sheet = sheet.and_then(|index| outer.sheets.get(index));
                let spec = SheetSpec {
                    book: Some((number + 1).to_string()),
                    first: sheet.cloned().unwrap_or_default(),
                    last: None,
                };
                Some((Some(spec), name.clone()))
            }
            Support::Same => None,
        }
    }

    fn table(&self, id: u32) -> Option<&TableNames> {
        self.tables.get(&id)
    }
}
