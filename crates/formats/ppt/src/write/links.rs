//! Ссылки и действия по щелчку.

use std::collections::HashMap;

use ro_codecs::bytes::Put;
use ro_odraw::write::container;
use ro_slides::{Link, Presentation, SlideId};

use super::records::{atom, string};
use crate::ids;

/// Адрес длиннее не помещается в запись.
const MAX_ADDRESS: usize = 2000;
const MAX_TITLE: usize = 200;

/// Ссылки документа. Одинаковые записываются один раз.
#[derive(Debug, Default)]
pub struct Links {
    known: HashMap<String, u32>,
    data: Vec<u8>,
    /// Номер в файле и место каждого слайда.
    slides: HashMap<SlideId, (u32, usize, String)>,
}

impl Links {
    /// `numbers` — номера слайдов в файле по порядку.
    pub fn new(deck: &Presentation, numbers: impl Iterator<Item = u32>) -> Self {
        let slides = deck.slides.iter().zip(numbers).enumerate();
        Self {
            slides: slides
                .map(|(at, (slide, number))| (slide.id, (number, at + 1, slide.title())))
                .collect(),
            ..Self::default()
        }
    }

    /// Запись действия. `None` — такого в файле не бывает.
    pub fn action(&mut self, link: &Link) -> Option<Vec<u8>> {
        // Действие, переход и вид ссылки.
        let (target, action, jump, kind) = match link {
            Link::Next => (0, 3, 1, 0xFF),
            Link::Previous => (0, 3, 2, 0xFF),
            Link::First => (0, 3, 3, 0xFF),
            Link::Last => (0, 3, 4, 0xFF),
            Link::End => (0, 3, 6, 0xFF),
            Link::Address(address) => {
                if address.encode_utf16().count() > MAX_ADDRESS {
                    return None;
                }
                (self.target(address, None), 4, 0, 8)
            }
            Link::Slide(id) => {
                let (number, place, title) = self.slides.get(id)?;
                // Запятые разделяют части места.
                let place = format!("{number},{place},{}", title.replace([',', '\n'], " "));
                (self.target(&place, Some(())), 4, 0, 7)
            }
            Link::Show(..) | Link::Blocked => return None,
        };
        let mut data = Vec::new();
        data.put_u32(0);
        data.put_u32(target);
        data.put(&[action, 0, jump, 0, kind, 0, 0, 0]);
        let own = atom(ids::ACTION_ATOM, 0, &data);
        Some(container(ids::ACTION, 0, &own))
    }

    /// Номер ссылки. `inner` — место внутри презентации, а не адрес.
    fn target(&mut self, text: &str, inner: Option<()>) -> u32 {
        let key = format!("{}{text}", u8::from(inner.is_some()));
        if let Some(number) = self.known.get(&key) {
            return *number;
        }
        let number = self.known.len() as u32 + 1;
        let mut data = atom(ids::LINK_ID, 0, &number.to_le_bytes());
        data.put(&string(0, text, MAX_TITLE));
        data.put(&match inner {
            Some(()) => string(3, text, MAX_TITLE + 32),
            None => string(1, text, MAX_ADDRESS),
        });
        self.data.put(&container(ids::LINK, 0, &data));
        self.known.insert(key, number);
        number
    }

    /// Перечень ссылок документа.
    pub fn write(&self) -> Vec<u8> {
        if self.known.is_empty() {
            return Vec::new();
        }
        let last = self.known.len() as u32;
        let mut data = atom(ids::OBJECTS_ATOM, 0, &last.to_le_bytes());
        data.put(&self.data);
        container(ids::OBJECTS, 0, &data)
    }
}
