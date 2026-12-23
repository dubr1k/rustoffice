//! Книга глазами читаемой формулы: листы, имена и внешние книги.

use ro_calc::Cell;
use ro_calc::syntax::SheetSpec;
use ro_codecs::bytes::Bytes;
use ro_ptg::{Body, Layout, Names, Source, TableNames};

use crate::lost::{Loss, Lost};
use crate::text;

#[derive(Debug, Clone)]
enum Support {
    /// Сама книга.
    Own,
    /// Функции надстроек.
    Addin(Vec<String>),
    /// Другая книга или программа.
    Outer,
}

#[derive(Debug, Default)]
pub struct Links {
    /// Листы по порядку книги.
    pub sheets: Vec<String>,
    /// Имена по порядку записи.
    pub names: Vec<String>,
    /// Номер листа каждого имени, считая с единицы; ноль — вся книга.
    pub scopes: Vec<usize>,
    supports: Vec<Support>,
    links: Vec<(u16, i16, i16)>,
}

/// Прочитанная формула.
#[derive(Debug, Clone, PartialEq)]
pub enum Formula {
    Text(String),
    /// Ячейка общей формулы или массива.
    Member(Cell),
    /// Ячейка таблицы «что если».
    DataTable,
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

impl Links {
    pub fn book(&mut self, mut input: Bytes) -> Option<()> {
        input.skip(2)?;
        self.supports.push(match input.u16()? {
            0x0401 => Support::Own,
            0x3A01 => Support::Addin(Vec::new()),
            _ => Support::Outer,
        });
        Some(())
    }

    /// Имя внешней книги или функция надстройки.
    pub fn outer(&mut self, mut input: Bytes) -> Option<()> {
        if let Some(Support::Addin(names)) = self.supports.last_mut() {
            input.skip(6)?;
            let mut name = text::short(&mut input).unwrap_or_default();
            // Русский Excel для Mac сохраняет имена «Пакета анализа» на русском.
            // Чужие надстройки не превращаем во встроенные функции по переводу.
            if !name.is_ascii()
                && let Some(entry) = ro_calc::catalog::by_russian_name(&name)
                && ro_ptg::is_toolpak(entry.name)
            {
                name = entry.name.to_owned();
            }
            names.push(name);
        }
        Some(())
    }

    pub fn sheets(&mut self, mut input: Bytes) -> Option<()> {
        for _ in 0..input.u16()? {
            let link = (input.u16()?, input.i16()?, input.i16()?);
            self.links.push(link);
        }
        Some(())
    }

    fn link(&self, link: u16) -> Option<(&Support, i16, i16)> {
        let (support, first, last) = self.links.get(usize::from(link))?;
        Some((self.supports.get(usize::from(*support))?, *first, *last))
    }

    /// Есть ли в книге связи с другими книгами.
    pub fn has_outer(&self) -> bool {
        let mut supports = self.supports.iter();
        supports.any(|support| matches!(support, Support::Outer))
    }

    pub fn tokens(&self, tokens: &[u8], extra: &[u8], origin: Cell, is_name: bool) -> Formula {
        let source = Source {
            layout: Layout::Biff8,
            names: self,
            origin,
            is_name,
        };
        match source.read(tokens, extra) {
            Some(Body::Text(text)) => Formula::Text(text),
            Some(Body::Member(cell)) => Formula::Member(cell),
            Some(Body::DataTable(_)) => Formula::DataTable,
            None => Formula::Unknown,
        }
    }

    /// Отмечает потерю формулы.
    pub fn lose(&self, lost: &mut Lost) {
        lost.add(if self.has_outer() {
            Loss::Outer
        } else {
            Loss::Formula
        });
    }
}

impl Names for Links {
    fn sheets(&self, link: u16) -> Option<Option<SheetSpec>> {
        let (support, first, last) = self.link(link)?;
        if !matches!(support, Support::Own) || first == -2 {
            return None;
        }
        let name = |index: i16| self.sheets.get(usize::try_from(index).ok()?).cloned();
        let Some((start, end)) = name(first).zip(name(last)) else {
            return Some(None);
        };
        Some(Some(SheetSpec {
            book: None,
            first: start,
            last: (first != last).then_some(end),
        }))
    }

    fn name(&self, index: u32) -> Option<(Option<SheetSpec>, String)> {
        let index = (index as usize).checked_sub(1)?;
        Some((None, self.names.get(index)?.clone()))
    }

    fn outer_name(&self, link: u16, index: u32) -> Option<(Option<SheetSpec>, String)> {
        let (support, first, _) = self.link(link)?;
        let at = (index as usize).checked_sub(1)?;
        match support {
            Support::Own => {
                // Excel указывает здесь всю книгу, даже если имя принадлежит
                // другому листу.
                let sheet = usize::try_from(first).ok();
                let sheet = sheet.or_else(|| self.scopes.get(at)?.checked_sub(1));
                let sheet = sheet.and_then(|index| self.sheets.get(index));
                let spec = sheet.map(|sheet| SheetSpec {
                    book: None,
                    first: sheet.clone(),
                    last: None,
                });
                Some((spec, self.names.get(at)?.clone()))
            }
            Support::Addin(names) => {
                let name = names.get(at)?;
                // Функции «Пакета анализа» с 2007 года встроены в Excel.
                Some((
                    None,
                    match ro_calc::catalog::find(name) {
                        Some(_) => name.clone(),
                        None => format!("_xll.{name}"),
                    },
                ))
            }
            Support::Outer => None,
        }
    }

    fn table(&self, _: u32) -> Option<&TableNames> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_another_sheet_keeps_its_sheet() {
        let links = Links {
            sheets: vec!["Отчёт".to_owned(), "Данные".to_owned()],
            names: vec!["Ставка".to_owned(), "Итог".to_owned()],
            scopes: vec![2, 0],
            supports: vec![Support::Own],
            links: vec![(0, -2, -2), (0, 0, 0)],
        };
        let own = |link, index| {
            let (spec, name) = links.outer_name(link, index).unwrap();
            (spec.map(|spec| spec.first), name)
        };
        assert_eq!(own(0, 1), (Some("Данные".to_owned()), "Ставка".to_owned()));
        assert_eq!(own(0, 2), (None, "Итог".to_owned()));
        assert_eq!(own(1, 2), (Some("Отчёт".to_owned()), "Итог".to_owned()));
    }
}
