//! Описание презентации: размер, шрифты, списки страниц и показы.

use ro_codecs::bytes::Put;
use ro_odraw::write::{container, picture_group};
use ro_slides::Presentation;

use super::Book;
use super::page::Sheet;
use super::records::{atom, list, string, versioned};
use super::shapes::OTHER;
use super::slides::NOTES_SIZE;
use super::steps::{master, units};
use crate::ids;

/// Пределы стороны слайда в единицах файла.
const SIDES: (i32, i32) = (0x240, 0x7E00);
/// Язык текста не указан: проверки правописания нет.
const NO_LANGUAGE: u16 = 0x0400;
pub(super) const MAX_NAME: usize = 31;

/// Страница в списке документа.
pub struct Entry {
    /// Номер объекта в файле.
    pub object: u32,
    pub id: u32,
    pub texts: u32,
    pub has_more: bool,
}

/// Списки образцов, слайдов и заметок по порядку.
pub struct Lists {
    pub masters: Vec<Entry>,
    pub slides: Vec<Entry>,
    pub notes: Vec<Entry>,
    /// Объект образца заметок или ноль.
    pub notes_master: u32,
}

fn entries(own: &[Entry], instance: u16) -> Vec<u8> {
    let mut data = Vec::new();
    for entry in own {
        let mut own = Vec::new();
        own.put_u32(entry.object);
        own.put_u32(u32::from(entry.has_more) << 2);
        own.put_u32(entry.texts);
        own.put_u32(entry.id);
        own.put_u32(0);
        data.put(&atom(ids::PERSIST, 0, &own));
    }
    list(ids::SLIDES, instance, &data)
}

fn head(deck: &Presentation, notes_master: u32) -> Vec<u8> {
    let side = |own: i64| units(own).clamp(SIDES.0, SIDES.1);
    let mut data = Vec::new();
    let size = [
        side(deck.width),
        side(deck.height),
        NOTES_SIZE.0,
        NOTES_SIZE.1,
    ];
    // За размерами идёт масштаб: одна вторая.
    for value in size.into_iter().chain([1, 2]) {
        data.put_i32(value);
    }
    data.put_u32(notes_master);
    data.put_u32(0);
    data.put_u16(1);
    // Обычный экран четыре к трём или свой размер.
    let is_screen = size[..2] == [5760, 4320];
    data.put_u16(if is_screen { 0 } else { 6 });
    // Примечания видны.
    data.put(&[0, 0, 0, 1]);
    versioned(1, ids::DOCUMENT_ATOM, 0, &data)
}

impl Book<'_> {
    fn environment(&self, first: &Sheet) -> Vec<u8> {
        let mut language = Vec::new();
        // Язык основного и второго письма.
        language.put_u32(0b110);
        language.put_u16(NO_LANGUAGE);
        language.put_u16(NO_LANGUAGE);
        let data = [
            self.fonts.write(),
            atom(ids::TEXT_LANGUAGE, 0, &language),
            master(OTHER, &first.other),
        ];
        container(ids::ENVIRONMENT, 0, &data.concat())
    }

    pub fn document(
        &self,
        lists: &Lists,
        first: &Sheet,
        project: Option<u32>,
        pictures: &mut Vec<u8>,
    ) -> Vec<u8> {
        let blips = self.blips.apart(pictures);
        let group = picture_group(&self.numbers, &self.blips, &blips);
        let mut data = head(self.deck, lists.notes_master);
        data.put(&self.links.write());
        data.put(&self.environment(first));
        data.put(&container(ids::DRAWING_GROUP, 0, &group));
        data.put(&entries(&lists.masters, 1));
        data.put(&project.map(super::macros::info).unwrap_or_default());
        data.put(&entries(&lists.slides, 0));
        data.put(&entries(&lists.notes, 2));
        data.put(&self.options());
        data.put(&self.shows(&lists.slides));
        data.put(&atom(ids::END, 0, &[]));
        container(ids::DOCUMENT, 0, &data)
    }

    /// Как идёт показ. Обычный показ отдельной записи не требует.
    fn options(&self) -> Vec<u8> {
        let own = self.deck.show_options;
        if own == ro_slides::ShowOptions::default() {
            return Vec::new();
        }
        let show = own.custom.and_then(|id| self.deck.custom_show(id));
        let mut data = Vec::new();
        // Красное перо и пять минут до перезапуска.
        data.put(&[0xFF, 0, 0, 0xFE]);
        data.put_u32(300_000);
        data.put_u32(0);
        let mut name: Vec<u16> = Vec::new();
        if let Some(show) = show {
            name.extend(show.name.encode_utf16());
        }
        name.resize(MAX_NAME + 1, 0);
        name.iter().for_each(|unit| data.put_u16(*unit));
        let flags = u16::from(own.uses_timings)
            | u16::from(show.is_some()) << 3
            | u16::from(!own.plays_voice) << 6
            | u16::from(own.loops) << 7;
        data.put_u16(flags);
        data.put_u16(0);
        versioned(1, ids::SHOW_OPTIONS, 0, &data)
    }

    fn shows(&self, slides: &[Entry]) -> Vec<u8> {
        let numbers: std::collections::HashMap<_, _> = self
            .deck
            .slides
            .iter()
            .zip(slides)
            .map(|(slide, entry)| (slide.id, entry.id))
            .collect();
        let mut data = Vec::new();
        for (index, show) in self.deck.custom_shows.iter().enumerate() {
            let mut places = Vec::new();
            for id in show.slides.iter().filter_map(|id| numbers.get(id).copied()) {
                places.put_u32(id);
            }
            let mut own = string(0, &show.name, MAX_NAME);
            own.put(&atom(ids::SHOW_SLIDES, 0, &places));
            data.put(&container(ids::SHOW, index as u16, &own));
        }
        list(ids::SHOWS, 0, &data)
    }
}
