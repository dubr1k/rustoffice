//! Ссылки и действия по щелчку.

use std::collections::HashMap;

use ro_odraw::Record;
use ro_slides::Link;

use super::{Reader, named};
use crate::ids;
use crate::lost::Loss;

/// Адреса, которые может открыть браузер или почта.
const SAFE: [&str; 5] = ["http://", "https://", "mailto:", "ftp://", "tel:"];

/// Куда ведёт ссылка: адрес и место внутри него.
#[derive(Debug, Clone, Default)]
pub(super) struct Target {
    address: Option<String>,
    place: Option<String>,
}

/// Ссылки документа по номерам.
pub(super) fn targets(document: &Record) -> HashMap<u32, Target> {
    let Some(list) = document.child(ids::OBJECTS) else {
        return HashMap::new();
    };
    let own = list.children().filter(|own| own.kind == ids::LINK);
    own.filter_map(|own| {
        let id = own.child(ids::LINK_ID)?.input().u32()?;
        let target = Target {
            address: named(&own, 1),
            place: named(&own, 3),
        };
        Some((id, target))
    })
    .collect()
}

impl Reader<'_> {
    /// Переход по записи действия.
    pub(super) fn link(&mut self, record: &Record) -> Option<Link> {
        let atom = record.child(ids::ACTION_ATOM)?;
        let mut input = atom.input();
        input.skip(4)?;
        let target = input.u32()?;
        let [action, _, jump, _] = input.array()?;
        let kind = input.u8()?;
        let link = match (action, jump) {
            // Без действия и переход к последнему показанному.
            (0, _) | (3, 0 | 5) => return None,
            (3, 1) => Some(Link::Next),
            (3, 2) => Some(Link::Previous),
            (3, 3) => Some(Link::First),
            (3, 4) => Some(Link::Last),
            (3, 6) => Some(Link::End),
            (4, _) => match kind {
                0 => Some(Link::Next),
                1 => Some(Link::Previous),
                2 => Some(Link::First),
                3 => Some(Link::Last),
                _ => self.target(target),
            },
            _ => None,
        };
        if link.is_none() {
            self.lost.add(Loss::Link);
        }
        link
    }

    fn target(&self, id: u32) -> Option<Link> {
        let own = self.targets.get(&id)?;
        if let Some(address) = &own.address {
            let start = address.to_ascii_lowercase();
            if SAFE.iter().any(|known| start.starts_with(known)) {
                return Some(Link::Address(address.clone()));
            }
        }
        // Место — номер слайда, его порядок и заголовок через запятую.
        let place = own.place.as_ref().or(own.address.as_ref())?;
        let slide = place.split(',').next()?;
        let slide = slide.trim().parse::<u32>().ok()?;
        self.slides.get(&slide).copied().map(Link::Slide)
    }
}
