//! Рисунок одной страницы: место фигур, фон и цвета.

use ro_codecs::bytes::Put;
use ro_odraw::write::{Blips, Drawn, Ink, container, drawing, put, space, turned};
use ro_odraw::{ANCHOR, Bounds, CHILD_ANCHOR, DATA, TEXT, id};
use ro_slides::Frame;
use ro_slides::shapes::{Color, Fill, Rgba, Slot, Theme};

use super::records::atom;
use super::steps::{Levels, units};
use super::{Book, loss::Loss};
use crate::ids;

/// Контейнер одной фигуры.
const SHAPE: u16 = 0xF004;
const CHILD: u32 = 0x02;
/// Фигура фона: прямоугольник без места.
const BACKGROUND: u32 = 0xC00;

/// Образец, которому подчиняются слайды.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    /// Номер, на который ссылаются слайды.
    pub id: u32,
    pub theme: Theme,
    /// Уровни заголовка, содержимого и прочего текста.
    pub title: Levels,
    pub body: Levels,
    pub other: Levels,
    /// Номера фигур заголовка и содержимого.
    pub holders: [u32; 2],
}

impl Sheet {
    pub fn levels(&self, kind: u16) -> &Levels {
        match kind {
            0 => &self.title,
            1 => &self.body,
            _ => &self.other,
        }
    }
}

/// Страница, которая собирается по одной фигуре.
pub struct Page<'p, 'a> {
    pub book: &'p mut Book<'a>,
    pub sheet: &'p Sheet,
    /// Тема страницы: у слайда карта цветов бывает своей.
    pub theme: Theme,
    /// Номер рисунка в презентации, с единицы.
    pub drawing: u16,
    /// Номер слайда в показе.
    pub number: usize,
    root: u32,
    /// Записанный текст: по нему сверяется прочитанное.
    pub said: String,
}

/// Цвета и картинки страницы для фигур.
pub struct Paints<'p> {
    theme: &'p Theme,
    blips: &'p mut Blips,
    load: &'p dyn Fn(&str) -> Option<Vec<u8>>,
}

impl Ink for Paints<'_> {
    fn color(&self, color: &Color) -> Rgba {
        color.resolve(self.theme)
    }

    fn picture(&mut self, resource: &str) -> Option<u32> {
        self.blips.add(&(self.load)(resource)?)
    }
}

/// Готовые записи одной фигуры сверх её вида.
#[derive(Default)]
pub struct Extra {
    /// Действия, заполнитель и нумерация.
    pub data: Vec<u8>,
    pub text: Vec<u8>,
}

impl<'p, 'a> Page<'p, 'a> {
    pub fn new(book: &'p mut Book<'a>, sheet: &'p Sheet, theme: Theme, number: usize) -> Self {
        book.drawings += 1;
        let drawing = book.drawings;
        let root = book.numbers.next(drawing);
        Self {
            book,
            sheet,
            theme,
            drawing,
            number,
            root,
            said: String::new(),
        }
    }

    pub fn next(&mut self) -> u32 {
        self.book.numbers.next(self.drawing)
    }

    pub fn paints<T>(&mut self, work: impl FnOnce(&mut Paints) -> T) -> T {
        let Book {
            deck,
            resource,
            blips,
            ..
        } = &mut *self.book;
        let load = |name: &str| {
            let added = deck.media.get(name).map(|own| own.bytes.to_vec());
            added.or_else(|| resource(name))
        };
        work(&mut Paints {
            theme: &self.theme,
            blips,
            load: &load,
        })
    }

    /// Фигура вместе с местом. Возвращает её номер.
    pub fn add(
        &mut self,
        drawn: &Drawn,
        frame: &Frame,
        is_child: bool,
        extra: &Extra,
        output: &mut Vec<u8>,
    ) -> u32 {
        if drawn.is_rough {
            self.book.losses.add(Loss::Look);
        }
        let id = self.next();
        let mut data = Vec::new();
        drawn.put(id, if is_child { CHILD } else { 0 }, &mut data);
        data.put(&place(
            &turned(&bounds(frame), is_sideways(frame)),
            is_child,
        ));
        if !extra.data.is_empty() {
            data.put(&container(DATA, 0, &extra.data));
        }
        if !extra.text.is_empty() {
            data.put(&container(TEXT, 0, &extra.text));
        }
        output.put(&container(SHAPE, 0, &data));
        id
    }

    /// Рисунок страницы из готовых фигур и фона.
    pub fn finish(&mut self, shapes: &[u8], background: &Fill) -> Vec<u8> {
        let id = self.next();
        let mut drawn = Drawn {
            kind: 1,
            ..Drawn::default()
        };
        self.book.losses.fill(background);
        self.paints(|paints| drawn.fill(background, paints));
        drawn.table.flag(id::LINE_FLAGS, 3, false);
        if drawn.is_rough {
            self.book.losses.add(Loss::Look);
        }
        let mut data = Vec::new();
        drawn.put(id, BACKGROUND, &mut data);
        let after = container(SHAPE, 0, &data);
        let numbers = &self.book.numbers;
        let whole = drawing(numbers, self.drawing, self.root, shapes, &after);
        container(ids::DRAWING, 0, &whole)
    }
}

/// Стоит ли фигура на боку: тогда записывается повёрнутая рамка.
pub fn is_sideways(frame: &Frame) -> bool {
    let turn = frame.rotation.rem_euclid(21_600_000);
    (2_700_000..8_100_000).contains(&turn) || (13_500_000..18_900_000).contains(&turn)
}

pub fn bounds(own: &Frame) -> Bounds {
    Bounds {
        left: units(own.x),
        top: units(own.y),
        right: units(own.x + own.width),
        bottom: units(own.y + own.height),
    }
}

/// Место на странице или в группе. Дальние места не помещаются в два байта.
pub fn place(own: &Bounds, is_child: bool) -> Vec<u8> {
    if is_child {
        return space(CHILD_ANCHOR, 0, own);
    }
    let sides = [own.top, own.left, own.right, own.bottom];
    let short: Result<Vec<i16>, _> = sides.iter().map(|own| i16::try_from(*own)).collect();
    let data: Vec<u8> = match short {
        Ok(short) => short.iter().flat_map(|own| own.to_le_bytes()).collect(),
        Err(_) => sides.iter().flat_map(|own| own.to_le_bytes()).collect(),
    };
    let mut output = Vec::new();
    put(&mut output, (0, 0, ANCHOR), &data);
    output
}

/// Цвета темы восемью цветами схемы: фон, текст, тень, заголовок, заливка и
/// акценты вместе со ссылками.
pub fn scheme(theme: &Theme, instance: u16) -> Vec<u8> {
    let slots = [
        Slot::Background1,
        Slot::Text1,
        Slot::Background2,
        Slot::Text2,
        Slot::Accent1,
        Slot::Accent2,
        Slot::Link,
        Slot::VisitedLink,
    ];
    let mut data = Vec::new();
    for slot in slots {
        let [red, green, blue, _] = Color::theme(slot).resolve(theme);
        data.put(&[red, green, blue, 0]);
    }
    atom(ids::SCHEME, instance, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_far_place_takes_long_numbers() {
        let near = Frame::new(0, 0, 914_400, 914_400);
        assert_eq!(place(&bounds(&near), false).len(), 16);
        let far = Frame::new(0, 0, 91_440_000, 914_400);
        assert_eq!(place(&bounds(&far), false).len(), 24);
    }
}
