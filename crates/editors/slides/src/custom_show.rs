//! Произвольные показы: списки слайдов под общим названием, и настройка
//! показа.

use std::sync::Arc;

use crate::{EditError, Presentation, SlideId};

/// Список слайдов в своём порядке. Слайд может стоять в нём несколько раз.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct CustomShow {
    /// Номер в файле. На него ссылаются переходы и настройка показа.
    pub id: u32,
    pub name: String,
    pub slides: Vec<SlideId>,
}

/// Все произвольные показы презентации. Операции хранят их целиком для точной
/// отмены.
pub type CustomShows = Arc<[CustomShow]>;

/// Как идёт показ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShowOptions {
    /// После последнего слайда показ начинается заново.
    pub loops: bool,
    /// Слайды сменяются сами, когда выходит их время.
    pub uses_timings: bool,
    /// Закадровый голос слайдов звучит.
    pub plays_voice: bool,
    /// Произвольный показ, который начинается вместо всей презентации.
    pub custom: Option<u32>,
}

impl Default for ShowOptions {
    fn default() -> Self {
        Self {
            loops: false,
            uses_timings: true,
            plays_voice: true,
            custom: None,
        }
    }
}

impl Presentation {
    pub fn custom_show(&self, id: u32) -> Option<&CustomShow> {
        self.custom_shows.iter().find(|known| known.id == id)
    }

    pub(crate) fn check_shows(&self, shows: &[CustomShow]) -> Result<(), EditError> {
        for (index, show) in shows.iter().enumerate() {
            if show.name.trim().is_empty() {
                return Err(EditError::NoName);
            }
            if show.slides.is_empty() {
                return Err(EditError::EmptyShow);
            }
            if shows[..index].iter().any(|known| known.id == show.id) {
                return Err(EditError::SameNumber);
            }
            for slide in &show.slides {
                self.index_of(*slide)?;
            }
        }
        Ok(())
    }

    /// Показы без слайдов, которых больше нет. Опустевший показ исчезает.
    pub(crate) fn shows_without(&self, removed: &[SlideId]) -> CustomShows {
        let is_touched = |show: &CustomShow| show.slides.iter().any(|id| removed.contains(id));
        if !self.custom_shows.iter().any(is_touched) {
            return self.custom_shows.clone();
        }
        let left = self.custom_shows.iter().map(|show| CustomShow {
            slides: show
                .slides
                .iter()
                .filter(|id| !removed.contains(id))
                .copied()
                .collect(),
            ..show.clone()
        });
        left.filter(|show| !show.slides.is_empty()).collect()
    }
}
