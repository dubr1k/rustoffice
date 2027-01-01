//! Произвольные показы ссылаются на постоянные номера слайдов. Выбор
//! начального показа, в отличие от списка, хранится по имени.

use std::collections::HashMap;

use ro_odraw::Record;
use ro_slides::{CustomShow, ShowOptions, SlideId};

use super::{Reader, named};
use crate::ids;
use crate::lost::Loss;

/// Указатель слайда занимает четыре байта. Ограничиваем и число повторов.
const MAX_STOPS: usize = 100_000;

impl Reader<'_> {
    pub(super) fn read_shows(&mut self) {
        let mut remaining = MAX_STOPS;
        let lists = self
            .document
            .children()
            .filter(|list| list.kind == ids::SHOWS);
        let entries = lists
            .flat_map(|list| list.children())
            .filter(|own| own.kind == ids::SHOW);
        let (shows, skipped) = CustomShow::from_named(entries.map(|record| {
            let name = named(&record, 0).unwrap_or_default();
            (name, stops(&record, &self.slides, &mut remaining))
        }));
        if skipped {
            self.lost.add(Loss::Shows);
        }
        if let Some(record) = self.document.child(ids::SHOW_OPTIONS) {
            match options(&record, &shows) {
                Some(settings) => self.deck.show_options = settings,
                None => self.lost.add(Loss::Shows),
            }
        }
        self.deck.custom_shows = shows;
    }
}

fn stops(
    record: &Record,
    numbers: &HashMap<u32, SlideId>,
    remaining: &mut usize,
) -> Option<Vec<SlideId>> {
    let places = record.child(ids::SHOW_SLIDES)?.data;
    if places.is_empty() || !places.len().is_multiple_of(4) {
        return None;
    }
    *remaining = remaining.checked_sub(places.len() / 4)?;
    places
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| numbers.get(&u32::from_le_bytes(*bytes)).copied())
        .collect()
}

fn options(record: &Record, shows: &[CustomShow]) -> Option<ShowOptions> {
    let mut input = record.input();
    // Цвет пера, пауза и диапазон слайдов предшествуют имени из 32 слов.
    input.skip(12)?;
    let mut name = input.utf16(32)?;
    name.truncate(name.find('\0').unwrap_or(name.len()));
    let flags = input.u16()?;
    let custom = if flags & 8 == 0 {
        None
    } else {
        Some(shows.iter().find(|show| show.name == name)?.id)
    };
    Some(ShowOptions {
        uses_timings: flags & 1 != 0,
        custom,
        plays_voice: flags & 64 == 0,
        loops: flags & 128 != 0,
    })
}
