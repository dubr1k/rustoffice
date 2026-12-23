//! Правка произвольных показов и настройки показа.

use ro_i18n::Phrase;

use super::sections::clean;
use crate::{
    CustomShow, EditError, Operation, Presentation, ShowOptions, SlideId, SlidesTransaction,
};

impl Presentation {
    /// Новый показ из этих слайдов. Возвращает и его номер.
    pub fn add_custom_show(
        &self,
        name: &str,
        slides: &[SlideId],
    ) -> Result<(u32, SlidesTransaction), EditError> {
        let name = clean(name)?;
        self.check_show_name(&name, None)?;
        let taken = |id: &u32| self.custom_show(*id).is_none();
        let id = self.lane.range().find(taken).unwrap_or_default();
        let mut shows = self.custom_shows.to_vec();
        shows.push(CustomShow {
            id,
            name,
            slides: slides.to_vec(),
        });
        let label = Phrase::new("Новый произвольный показ", "New custom show");
        Ok((id, self.replace_shows(label, shows)?))
    }

    /// Меняет название и состав показа. `None` оставляет прежнее.
    pub fn change_custom_show(
        &self,
        id: u32,
        name: Option<&str>,
        slides: Option<&[SlideId]>,
    ) -> Result<SlidesTransaction, EditError> {
        let mut shows = self.custom_shows.to_vec();
        let known = shows.iter_mut().find(|known| known.id == id);
        let known = known.ok_or(EditError::UnknownShow(id))?;
        if let Some(name) = name {
            known.name = clean(name)?;
            self.check_show_name(&known.name, Some(id))?;
        }
        if let Some(slides) = slides {
            known.slides = slides.to_vec();
        }
        let label = Phrase::new("Произвольный показ", "Custom show");
        self.replace_shows(label, shows)
    }

    /// Убирает показ. Слайды остаются, настройка возвращается ко всей
    /// презентации.
    pub fn remove_custom_show(&self, id: u32) -> Result<SlidesTransaction, EditError> {
        self.custom_show(id).ok_or(EditError::UnknownShow(id))?;
        let label = Phrase::new("Удаление произвольного показа", "Delete custom show");
        let left = self.custom_shows.iter().filter(|known| known.id != id);
        let mut operations = Vec::new();
        if self.show_options.custom == Some(id) {
            operations.push(Operation::SetShowOptions(ShowOptions {
                custom: None,
                ..self.show_options
            }));
        }
        operations.push(Operation::SetCustomShows(left.cloned().collect()));
        Ok(SlidesTransaction::new(label, operations))
    }

    pub fn set_show_options(&self, options: ShowOptions) -> Result<SlidesTransaction, EditError> {
        if let Some(id) = options.custom {
            self.custom_show(id).ok_or(EditError::UnknownShow(id))?;
        }
        let operations = match options == self.show_options {
            true => Vec::new(),
            false => vec![Operation::SetShowOptions(options)],
        };
        let label = Phrase::new("Настройка показа", "Slide show settings");
        Ok(SlidesTransaction::new(label, operations))
    }

    /// PowerPoint различает показы по названию.
    fn check_show_name(&self, name: &str, own: Option<u32>) -> Result<(), EditError> {
        let name = name.to_lowercase();
        let mut others = self.custom_shows.iter().filter(|show| Some(show.id) != own);
        match others.any(|show| show.name.to_lowercase() == name) {
            true => Err(EditError::SameName),
            false => Ok(()),
        }
    }

    fn replace_shows(
        &self,
        label: Phrase,
        shows: Vec<CustomShow>,
    ) -> Result<SlidesTransaction, EditError> {
        self.check_shows(&shows)?;
        let operations = match *shows == *self.custom_shows {
            true => Vec::new(),
            false => vec![Operation::SetCustomShows(shows.into())],
        };
        Ok(SlidesTransaction::new(label, operations))
    }
}
