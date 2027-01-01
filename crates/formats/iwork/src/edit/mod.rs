//! Правка файла iWork на месте. Новых объектов программа не создаёт: меняются
//! тексты, значения ячеек и отдельные настройки, а всё остальное копируется из исходника.

mod flow;
mod keynote;
mod numbers;
mod pages;
#[cfg(test)]
mod tests;
mod typed;

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use ro_i18n::Phrase;
use ro_opc::Package;

use crate::file::{File, Message};
use crate::lost::Lost;
use crate::table::{self, Cells, Content, Table};
use crate::text::{Texts, story};
use crate::{IworkError, ids};

pub use keynote::write as write_deck;
pub use numbers::write as write_book;
pub use pages::write as write_text;

/// Где абзац редактора лежит в файле.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// Текст и номер абзаца в нём.
    Line(u64, usize),
    /// Таблица, строка и столбец.
    Cell(u64, u32, u32),
}

/// Что в файле осталось прежним, хотя в редакторе изменилось.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kept {
    Look,
    Formula,
    Size,
    Order,
    Text,
    Table,
}

impl Kept {
    fn phrase(self) -> Phrase {
        match self {
            Self::Look => Phrase::new(
                "В копии сохранены исходное оформление, рисунки, диаграммы и комментарии",
                "The copy retains the original formatting, images, charts and comments",
            ),
            Self::Formula => Phrase::new(
                "Новые и изменённые формулы записаны значениями",
                "New and changed formulas were written as values",
            ),
            Self::Size => Phrase::new(
                "Ячейки за пределами таблиц исходного файла не записаны",
                "Cells outside the tables of the source file were not written",
            ),
            Self::Order => Phrase::new(
                "Добавленные, удалённые и переставленные листы, слайды, таблицы и объекты не записаны",
                "Added, deleted and moved sheets, slides, tables and objects were not written",
            ),
            Self::Text => Phrase::new(
                "Часть изменённого текста не записана: в исходном файле для него нет места",
                "Some changed text was not written: the source file has no place for it",
            ),
            Self::Table => Phrase::new(
                "Часть таблиц не изменена: они записаны старой версией программы",
                "Some tables were not changed: an old version of the app wrote them",
            ),
        }
    }
}

/// Правки одного файла.
pub struct Edits<'a> {
    pub file: &'a File,
    changed: HashMap<u64, Vec<u8>>,
    kept: BTreeSet<Kept>,
    /// Что должно прочитаться из готового файла.
    flags: Vec<(u64, u32, u64, bool)>,
    stories: Vec<(u64, Vec<String>)>,
    cells: Vec<(u64, Cells)>,
}

impl<'a> Edits<'a> {
    pub fn new(file: &'a File) -> Self {
        Self {
            file,
            changed: HashMap::new(),
            kept: BTreeSet::from([Kept::Look]),
            flags: Vec::new(),
            stories: Vec::new(),
            cells: Vec::new(),
        }
    }

    pub fn keep(&mut self, own: Kept) {
        self.kept.insert(own);
    }

    /// Объект вместе с уже сделанными правками.
    pub fn message(&self, id: u64, kinds: &[u32]) -> Option<Message<'_>> {
        let own = self.file.get(Some(id), kinds)?;
        Some(self.changed.get(&id).map_or(own, |own| Message::new(own)))
    }

    pub fn put(&mut self, id: u64, message: Vec<u8>) {
        self.changed.insert(id, message);
    }

    /// Меняет одно логическое поле, не затрагивая незнакомые записи.
    fn flag(&mut self, id: u64, kind: u32, field: u64, value: bool) -> Result<(), IworkError> {
        let own = self
            .message(id, &[kind])
            .ok_or(IworkError::UnsupportedEdit)?;
        if own.has(field) && own.flag(field).is_none() {
            return Err(IworkError::UnsupportedEdit);
        }
        let fresh = own
            .with_numbers(&[(field, u64::from(value))])
            .ok_or(IworkError::Unverified)?;
        self.put(id, fresh);
        self.flags.push((id, kind, field, value));
        Ok(())
    }

    pub fn story(&mut self, id: u64, changes: &story::Changes) {
        if changes.is_empty() {
            return;
        }
        let own = self.message(id, &ids::STORAGES);
        match own.and_then(|own| story::write(own, changes)) {
            Some(own) => {
                if own.has_refused {
                    self.keep(Kept::Text);
                }
                self.put(id, own.message);
                self.stories.push((id, own.lines));
            }
            None => self.keep(Kept::Text),
        }
    }

    /// Записывает ячейки. Оформленный текст меняется внутри своего текста.
    pub fn table(&mut self, id: u64, cells: Cells) {
        let file = self.file;
        let Some(own) = Table::read(file, id, &mut Lost::default()) else {
            self.keep(Kept::Table);
            return;
        };
        let mut plain = Cells::new();
        for (at, (value, keeps_formula)) in cells {
            let area = own.area(at.0, at.1);
            if at.0 >= own.rows || at.1 >= own.columns || at != (area.rows.0, area.columns.0) {
                self.keep(Kept::Size);
                continue;
            }
            let entry = own.cells.get(&at).copied().unwrap_or_default();
            let storage = match entry.content {
                Content::Rich(_) => own.storage(file, &entry),
                _ => None,
            };
            if let (Some(storage), table::Entered::Text(text)) = (storage, &value) {
                self.replace(storage, text);
                continue;
            }
            plain.insert(at, (value, keeps_formula));
        }
        if plain.is_empty() {
            return;
        }
        match table::write(self, id, &plain) {
            Some(()) => self.cells.push((id, plain)),
            None => self.keep(Kept::Table),
        }
    }

    /// Заменяет весь текст, сохраняя оформление одинаковых абзацев.
    fn replace(&mut self, storage: u64, text: &str) {
        let own = self.message(storage, &ids::STORAGES);
        let before = own.map(story::lines).unwrap_or_default();
        let after: Vec<String> = text.split('\n').map(str::to_owned).collect();
        self.story(storage, &flow::lines(&before, &after));
    }

    /// Не выдаём частичную копию Numbers или Keynote при потере текста,
    /// ячеек и правок структуры. Предупреждение о замене формул остаётся.
    fn checked(
        self,
        check: impl FnOnce(&File) -> bool,
    ) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
        for kept in &self.kept {
            match kept {
                Kept::Look | Kept::Formula => {}
                Kept::Order => return Err(IworkError::Structure),
                Kept::Size => return Err(IworkError::CellRange),
                Kept::Table | Kept::Text => return Err(IworkError::UnsupportedEdit),
            }
        }
        self.save_with(check)
    }

    pub fn save(self) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
        self.save_with(|_| true)
    }

    /// Собирает файл и читает его заново: правки должны быть на месте.
    fn save_with(
        self,
        check: impl FnOnce(&File) -> bool,
    ) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
        let bytes: Arc<[u8]> = self.file.save(&self.changed)?.into();
        let limits = self.file.limits();
        let package = Package::open_archive(Arc::clone(&bytes), limits);
        let package = package.map_err(|_| IworkError::Unverified)?;
        let file = File::open(package).map_err(|_| IworkError::Unverified)?;
        let is_same = file.has_damage == self.file.has_damage
            && file.family() == self.file.family()
            && self.flags.iter().all(|(id, kind, field, value)| {
                let own = file.get(Some(*id), &[*kind]);
                own.and_then(|own| own.flag(*field)) == Some(*value)
            })
            && self.stories.iter().all(|(id, lines)| {
                let own = file.get(Some(*id), &ids::STORAGES);
                own.is_some_and(|own| story::lines(own) == *lines)
            })
            && self.cells.iter().all(|(id, cells)| has(&file, *id, cells));
        if !is_same || !check(&file) {
            return Err(IworkError::Unverified);
        }
        let notices = self.kept.into_iter().map(Kept::phrase).collect();
        Ok((bytes.to_vec(), notices))
    }
}

/// Есть ли в таблице все эти значения.
fn has(file: &File, id: u64, cells: &Cells) -> bool {
    let Some(own) = Table::read(file, id, &mut Lost::default()) else {
        return false;
    };
    let mut texts = Texts::new(file);
    cells.iter().all(|(at, (value, keeps_formula))| {
        let entry = own.cells.get(at).copied().unwrap_or_default();
        let read = own.value(&mut texts, file, &entry);
        let is_same = match (value, read) {
            (table::Entered::Blank, ro_calc::Value::Blank)
            | (table::Entered::Error, ro_calc::Value::Error(_)) => true,
            (table::Entered::Number(own), ro_calc::Value::Number(read)) => {
                // Дата проходит через секунды.
                (own - read).abs() <= own.abs().max(1.0) * 1e-9
            }
            (table::Entered::Bool(own), ro_calc::Value::Bool(read)) => *own == read,
            (table::Entered::Text(own), ro_calc::Value::Text(read)) => **own == *read,
            _ => false,
        };
        is_same && entry.formula.is_some() == *keeps_formula
    })
}

fn text(own: &str) -> table::Entered {
    match own.is_empty() {
        true => table::Entered::Blank,
        false => table::Entered::Text(Rc::from(own)),
    }
}
