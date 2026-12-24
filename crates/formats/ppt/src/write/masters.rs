//! Образцы: каждый используемый макет становится отдельным.

use ro_codecs::bytes::Put;
use ro_odraw::write::container;
use ro_slides::shapes::{Color, Fill, Slot, Theme};
use ro_slides::{
    Frame, HolderKey, LayoutId, LevelStyle, Placeholder, Shape, TextParagraph, TextRun,
    resolve_levels,
};

use super::Book;
use super::page::{Page, Sheet, scheme};
use super::records::{string, versioned};
use super::shapes::{OTHER, Role};
use super::steps::{Levels, Tongue, master};
use crate::ids;

/// Номера образцов отличаются от номеров слайдов старшим битом.
const FIRST: u32 = 0x8000_0000;
const MAX_NAME: usize = 255;

/// Заполнители образца: вид, номер вида в файле, вид текста и запись поля.
pub const HOLDERS: [(Placeholder, u8, u16, u16); 5] = [
    (Placeholder::Title, 1, 0, 0),
    (Placeholder::Body, 2, 1, 0),
    (Placeholder::Date, 7, OTHER, ids::ANY_DATE_FIELD),
    (Placeholder::Footer, 9, OTHER, ids::FOOTER_FIELD),
    (Placeholder::SlideNumber, 8, OTHER, ids::NUMBER_FIELD),
];

/// Вид оформления, общий для подзаголовка и содержимого.
fn is_kind(shape: &Shape, kind: Placeholder) -> bool {
    match shape.placeholder() {
        Some(Placeholder::Subtitle) => kind == Placeholder::Body,
        own => own == Some(kind),
    }
}

/// Сведения о странице: вид, заполнители, образец, заметки и что брать у
/// образца.
pub fn head(kind: u32, holders: &[u8], master: u32, notes: u32, flags: u16) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u32(kind);
    let mut list = [0; 8];
    for (place, own) in list.iter_mut().zip(holders) {
        *place = *own;
    }
    data.put(&list);
    data.put_u32(master);
    data.put_u32(notes);
    data.put_u16(flags);
    data.put_u16(0);
    versioned(2, ids::SLIDE_ATOM, 0, &data)
}

/// Фон темы, если своего нет.
pub fn usual() -> Fill {
    Fill::Solid(Color::theme(Slot::Background1))
}

impl Book<'_> {
    fn steps(&mut self, theme: &Theme, levels: &[LevelStyle]) -> Levels {
        let mut tongue = Tongue {
            theme,
            fonts: &mut self.fonts,
            shrink: (0, 0),
            is_rough: false,
        };
        tongue.levels(levels)
    }

    /// Уровни текста макета.
    fn sheet(&mut self, at: usize, index: usize) -> Sheet {
        let deck = self.deck;
        let id = LayoutId(at as u32);
        let Some(layout) = deck.layouts.get(at) else {
            let theme = Theme::default();
            let levels = self.steps(&theme, &[]);
            return Sheet {
                id: FIRST + index as u32,
                theme,
                title: levels.clone(),
                body: levels.clone(),
                other: levels,
                holders: [0; 2],
            };
        };
        let theme = deck.theme(&layout.page).into_owned();
        let mut levels = |kind: Option<&str>, number: Option<u32>| {
            let key = kind.map(|kind| HolderKey {
                kind: Some(kind.to_owned()),
                index: number,
            });
            let own = resolve_levels(&deck.inherited(id, key.as_ref()).levels);
            self.steps(&theme, &own)
        };
        Sheet {
            id: FIRST + index as u32,
            title: levels(Some("title"), None),
            body: levels(Some("body"), Some(1)),
            other: levels(None, None),
            theme,
            holders: [0; 2],
        }
    }

    /// Образец из макета. `at` — номер макета, `index` — номер образца.
    pub fn master(&mut self, at: usize, index: usize) -> (Sheet, Vec<u8>) {
        let mut sheet = self.sheet(at, index);
        let deck = self.deck;
        let layout = deck.layouts.get(at);
        let base = layout.and_then(|layout| deck.masters.get(layout.master));
        let mut page = Page::new(self, &sheet, sheet.theme.clone(), 1);
        let mut shapes = Vec::new();
        let below = base.filter(|_| layout.is_some_and(|layout| layout.shows_master));
        for shape in below.iter().flat_map(|own| &own.shapes) {
            page.shape(shape, None, 0, &mut shapes);
        }
        let own = layout.map(|layout| layout.page.shapes.as_slice());
        let own = own.unwrap_or_default();
        for shape in own.iter().filter(|shape| shape.holder.is_none()) {
            page.shape(shape, None, 0, &mut shapes);
        }
        // Образцу положены все пять заполнителей, даже если у макета их нет.
        let from = base.map(|own| own.page.shapes.as_slice());
        let from = from.unwrap_or_default();
        let mut holders = [0; 2];
        for (position, (kind, number, text, field)) in HOLDERS.into_iter().enumerate() {
            let known = own.iter().chain(from).find(|own| is_kind(own, kind));
            let stub = stub(known, kind, (deck.width, deck.height));
            let role = Role {
                kind: number,
                position: position as u32,
                text,
                master: None,
                field,
            };
            let id = page.shape(&stub, Some(role), 0, &mut shapes);
            if let Some(place) = holders.get_mut(position) {
                *place = id.unwrap_or_default();
            }
        }
        let fill = layout.and_then(|layout| deck.background(&layout.page));
        let fill = fill.map(|own| own.fill.clone()).unwrap_or_else(usual);
        let drawing = page.finish(&shapes, &fill);
        sheet.holders = holders;

        let mut data = head(1, &HOLDERS.map(|own| own.1), 0, 0, 0);
        data.put(&scheme(&sheet.theme, 6));
        data.put(&master(0, &sheet.title));
        data.put(&master(1, &sheet.body));
        if index == 0 {
            data.put(&master(2, &sheet.other));
        }
        data.put(&master(OTHER, &sheet.other));
        data.put(&drawing);
        data.put(&scheme(&sheet.theme, 1));
        let name = layout.map_or("", |layout| layout.name.trim());
        let name = match name {
            "" => format!("Master {}", index + 1),
            name => name.to_owned(),
        };
        data.put(&string(2, &name, MAX_NAME));
        (sheet, container(ids::MASTER, 0, &data))
    }
}

/// Фигура заполнителя с подсказкой или полем внутри.
fn stub(known: Option<&Shape>, kind: Placeholder, size: (i64, i64)) -> Shape {
    let mut own = known.cloned().unwrap_or_else(|| Shape {
        frame: usual_place(kind, size),
        wraps: true,
        insets: ro_slides::INSETS,
        ..Shape::default()
    });
    own.link = None;
    let is_field = !matches!(kind, Placeholder::Title | Placeholder::Body);
    let is_empty = own.text.iter().flatten().all(TextParagraph::is_empty);
    if is_field || is_empty {
        // Вид знаков берётся у самого заполнителя.
        let line = own.text.iter().flatten().next().cloned();
        let line = line.unwrap_or_default();
        let run = line.runs.first().cloned().unwrap_or_default();
        own.text = Some(vec![TextParagraph {
            runs: vec![TextRun {
                text: if is_field { "*" } else { "…" }.to_owned(),
                is_number: is_field,
                date_format: None,
                link: None,
                ..run
            }],
            ..line
        }]);
    }
    own
}

/// Обычные места заполнителей в долях слайда.
fn usual_place(kind: Placeholder, (width, height): (i64, i64)) -> Frame {
    let place = |x: i64, y: i64, wide: i64, high: i64| {
        let (across, down) = (width / 100, height / 100);
        Frame::new(x * across, y * down, wide * across, high * down)
    };
    match kind {
        Placeholder::Title => place(5, 4, 90, 17),
        Placeholder::Date => place(5, 92, 23, 7),
        Placeholder::Footer => place(34, 92, 32, 7),
        Placeholder::SlideNumber => place(72, 92, 23, 7),
        _ => place(5, 23, 90, 66),
    }
}
