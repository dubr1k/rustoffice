//! Секции: создание, название, порядок и удаление без потери слайдов.

use ro_i18n::Phrase;

use crate::section::Section;
use crate::{EditError, Operation, Presentation, Selection, SlideId, SlidesTransaction};

/// Название в одну строку без управляющих знаков.
pub(super) fn clean(name: &str) -> Result<String, EditError> {
    let words = name.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    match words.is_empty() {
        true => Err(EditError::NoName),
        false => Ok(words.join(" ")),
    }
}

impl Presentation {
    fn known_section(&self, section: usize) -> Result<&Section, EditError> {
        let known = self.sections.get(section);
        known.ok_or(EditError::UnknownSection(section + 1))
    }

    /// Начинает секцию с указанного слайда. Слайды до него остаются в прежней
    /// секции. Если секций ещё не было, они получают название `rest`.
    pub fn add_section(
        &self,
        slide: SlideId,
        name: &str,
        rest: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let at = self.index_of(slide)?;
        let name = clean(name)?;
        let mut sections = self.sections.to_vec();
        let mut index = 0;
        let mut moved = self.slides.len();
        if let Some(own) = self.section_of(at) {
            let range = self.section_range(own).unwrap_or_default();
            moved = range.end - at;
            sections[own].count -= moved;
            index = own + 1;
        } else if at > 0 {
            moved -= at;
            sections.push(Section {
                id: self.free_section(rest),
                name: clean(rest)?,
                count: at,
                source: None,
            });
            index = 1;
        }
        let taken: Vec<&str> = sections.iter().map(|known| known.id.as_str()).collect();
        let id = crate::section::free_id(&name, &taken);
        let added = Section {
            id,
            name,
            count: moved,
            source: None,
        };
        sections.insert(index, added);
        Ok(SlidesTransaction::single(
            Phrase::new("Новая секция", "New section"),
            Operation::SetSections(sections.into()),
        )
        .select(Selection::slide(slide)))
    }

    pub fn rename_section(
        &self,
        section: usize,
        name: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.known_section(section)?;
        let name = clean(name)?;
        let mut operations = Vec::new();
        if known.name != name {
            let mut sections = self.sections.to_vec();
            sections[section].name = name;
            operations.push(Operation::SetSections(sections.into()));
        }
        let label = Phrase::new("Название секции", "Rename section");
        Ok(SlidesTransaction::new(label, operations))
    }

    /// Убирает секцию. Её слайды переходят в предыдущую, у первой — в следующую.
    pub fn remove_section(&self, section: usize) -> Result<SlidesTransaction, EditError> {
        let count = self.known_section(section)?.count;
        let mut sections = self.sections.to_vec();
        sections.remove(section);
        if let Some(near) = sections.get_mut(section.saturating_sub(1)) {
            near.count += count;
        }
        Ok(SlidesTransaction::single(
            Phrase::new("Удаление секции", "Remove section"),
            Operation::SetSections(sections.into()),
        ))
    }

    /// Ставит секцию вместе со слайдами на место `to`, считая после переноса.
    pub fn move_section(&self, section: usize, to: usize) -> Result<SlidesTransaction, EditError> {
        self.known_section(section)?;
        let to = to.min(self.sections.len() - 1);
        let step = Operation::MoveSection { from: section, to };
        let operations = if section == to {
            Vec::new()
        } else {
            vec![step]
        };
        let label = Phrase::new("Порядок секций", "Reorder sections");
        Ok(SlidesTransaction::new(label, operations))
    }

    /// Переносит слайд в секцию. Место `to` ограничено её пределами.
    pub fn move_slide_into(
        &self,
        slide: SlideId,
        to: usize,
        section: usize,
    ) -> Result<SlidesTransaction, EditError> {
        self.known_section(section)?;
        let from = self.index_of(slide)?;
        let mut sections = self.sections_without(from..from + 1).to_vec();
        let start: usize = sections[..section].iter().map(|known| known.count).sum();
        let to = to.clamp(start, start + sections[section].count);
        sections[section].count += 1;
        let operations = match from == to && *sections == *self.sections {
            true => Vec::new(),
            false => vec![Operation::MoveSlide {
                from,
                to,
                sections: Some(sections.into()),
            }],
        };
        let label = Phrase::new("Порядок слайдов", "Reorder slides");
        Ok(SlidesTransaction::new(label, operations).select(Selection::slide(slide)))
    }
}
