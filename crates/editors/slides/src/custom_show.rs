//! Произвольные показы: списки слайдов под общим названием, и настройка
//! показа.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::{EditError, Presentation, Slide, SlideId};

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

impl CustomShow {
    /// Собирает показы, на которые ссылаются по имени. Если потерялась хотя
    /// бы одна остановка или имена совпадают, такой показ нельзя выбирать.
    /// Возвращает допустимые показы и признак пропуска.
    pub fn from_named(
        entries: impl Iterator<Item = (String, Option<Vec<SlideId>>)>,
    ) -> (CustomShows, bool) {
        let mut shows = Vec::new();
        let mut names = HashSet::new();
        let mut duplicates = HashSet::new();
        let mut skipped = false;
        for (index, (name, slides)) in entries.enumerate() {
            if index >= 4096 {
                skipped = true;
                break;
            }
            let key = name.to_lowercase();
            if !names.insert(key.clone()) {
                duplicates.insert(key);
                skipped = true;
                continue;
            }
            let Some(slides) = slides.filter(|ids| !ids.is_empty() && !name.trim().is_empty())
            else {
                skipped = true;
                continue;
            };
            shows.push(Self {
                id: index as u32,
                name,
                slides,
            });
        }
        shows.retain(|show| !duplicates.contains(&show.name.to_lowercase()));
        (shows.into(), skipped)
    }
}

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

    /// В копии слайдов того же состава и порядка могут быть другие номера.
    /// Переносим каждое вхождение, включая повторные и скрытые слайды.
    pub fn shows_for_slides(&self, slides: &[Slide]) -> Option<CustomShows> {
        if self.custom_shows.is_empty() {
            return self
                .show_options
                .custom
                .is_none()
                .then(CustomShows::default);
        }
        let numbers: HashMap<_, _> = self
            .slides
            .iter()
            .zip(slides)
            .map(|(old, new)| (old.id, new.id))
            .collect();
        if numbers.len() != self.slides.len()
            || numbers.len() != slides.len()
            || numbers.values().collect::<HashSet<_>>().len() != slides.len()
        {
            return None;
        }
        let mut ids = HashSet::new();
        let mut shows = self.custom_shows.to_vec();
        for show in &mut shows {
            if !ids.insert(show.id) || show.slides.is_empty() || show.name.trim().is_empty() {
                return None;
            }
            for slide in &mut show.slides {
                *slide = *numbers.get(slide)?;
            }
        }
        if self
            .show_options
            .custom
            .is_some_and(|id| !ids.contains(&id))
        {
            return None;
        }
        Some(shows.into())
    }

    /// Показы, которые в копии распознаются по имени, а не по номеру.
    /// Сверяем также выбор при запуске. Прочие настройки зависят от формата.
    pub fn same_custom_shows(&self, copy: &Self) -> bool {
        let Some(expected) = self.shows_for_slides(&copy.slides) else {
            return false;
        };
        expected.len() == copy.custom_shows.len()
            && expected
                .iter()
                .zip(copy.custom_shows.iter())
                .all(|(before, after)| {
                    before.name == after.name
                        && before.slides == after.slides
                        && (self.show_options.custom == Some(before.id))
                            == (copy.show_options.custom == Some(after.id))
                })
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
