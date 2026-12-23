//! Секции: подряд идущие слайды под общим названием.
//!
//! Секция хранит число своих слайдов, а не их номера. Поэтому слайд всегда
//! лежит ровно в одной секции, а их порядок совпадает с порядком показа.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use crate::{EditError, Presentation};

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Section {
    /// Идентификатор файла: GUID в фигурных скобках.
    pub id: String,
    pub name: String,
    /// Сколько слайдов в секции. Пустая секция допустима.
    pub count: usize,
    /// Место секции в исходном файле. Оттуда берётся всё, чего модель не знает.
    pub source: Option<usize>,
}

/// Состав секций целиком. Операции хранят его для точной отмены.
pub type Sections = Arc<[Section]>;

/// Номер секции, в которой лежит слайд. Пустые секции пропускаются.
fn home(sections: &[Section], slide: usize) -> Option<usize> {
    let mut end = 0;
    sections.iter().position(|section| {
        end += section.count;
        slide < end
    })
}

fn range(sections: &[Section], index: usize) -> Range<usize> {
    let start = sections[..index].iter().map(|known| known.count).sum();
    start..start + sections[index].count
}

/// Секция для нового места: та же, что у предыдущего слайда.
pub(crate) fn beside(sections: &[Section], at: usize) -> usize {
    home(sections, at.saturating_sub(1)).unwrap_or(0)
}

impl Presentation {
    /// Номер секции слайда, стоящего на месте `slide`.
    pub fn section_of(&self, slide: usize) -> Option<usize> {
        home(&self.sections, slide)
    }

    /// Места слайдов секции.
    pub fn section_range(&self, section: usize) -> Option<Range<usize>> {
        (section < self.sections.len()).then(|| range(&self.sections, section))
    }

    /// Свободный идентификатор. Одинаковые правки дают одинаковый файл,
    /// поэтому случайности здесь нет.
    pub(crate) fn free_section(&self, name: &str) -> String {
        let taken: Vec<&str> = self
            .sections
            .iter()
            .map(|known| known.id.as_str())
            .collect();
        free_id(name, &taken)
    }

    pub(crate) fn check_sections(
        &self,
        sections: &[Section],
        slides: usize,
    ) -> Result<(), EditError> {
        let total: usize = sections.iter().map(|known| known.count).sum();
        match sections.is_empty() || total == slides {
            true => Ok(()),
            false => Err(EditError::UnknownPlace(total)),
        }
    }

    /// Секции после вставки `count` слайдов.
    pub(crate) fn sections_with(&self, at: usize, count: usize) -> Sections {
        let mut sections = self.sections.to_vec();
        let index = beside(&sections, at);
        if let Some(section) = sections.get_mut(index) {
            section.count += count;
        }
        sections.into()
    }

    pub(crate) fn sections_without(&self, removed: Range<usize>) -> Sections {
        let mut start = 0;
        let shrunk = self.sections.iter().map(|section| {
            let end = start + section.count;
            let lost = removed
                .end
                .min(end)
                .saturating_sub(removed.start.max(start));
            start = end;
            Section {
                count: section.count - lost,
                ..section.clone()
            }
        });
        shrunk.collect()
    }

    /// Секции после переноса слайда. Пока новое место прилегает к своей
    /// секции, слайд остаётся в ней.
    pub(crate) fn sections_moved(&self, from: usize, to: usize) -> Sections {
        let Some(own) = home(&self.sections, from) else {
            return self.sections.clone();
        };
        let mut sections = self.sections.to_vec();
        sections[own].count -= 1;
        let near = range(&sections, own);
        let index = match (near.start..=near.end).contains(&to) {
            true => own,
            false => beside(&sections, to),
        };
        sections[index].count += 1;
        sections.into()
    }
}

/// Свободный GUID для секции с таким названием.
pub fn free_id(name: &str, taken: &[&str]) -> String {
    let hash = |salt: usize| {
        let mut hasher = DefaultHasher::new();
        (name, taken, salt).hash(&mut hasher);
        hasher.finish()
    };
    let mut salt = 0;
    loop {
        let (a, b) = (hash(salt), hash(salt + 1));
        // Версия 4 и вариант RFC 4122, как у остальных программ.
        let id = format!(
            "{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}",
            a >> 32,
            (a >> 16) & 0xFFFF,
            a & 0xFFF,
            0x8000 | (b >> 48) & 0x3FFF,
            b & 0xFFFF_FFFF_FFFF,
        );
        if !taken.iter().any(|known| known.eq_ignore_ascii_case(&id)) {
            return id;
        }
        salt += 2;
    }
}
