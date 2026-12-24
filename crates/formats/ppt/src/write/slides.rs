//! Слайды и страницы заметок.

use ro_codecs::bytes::Put;
use ro_odraw::write::{Drawn, container};
use ro_slides::{Frame, Placeholder, Shape, ShapeKind, Slide};

use super::loss::Loss;
use super::masters::{HOLDERS, head, usual};
use super::page::{Extra, Page, Sheet, scheme};
use super::records::{atom, string, versioned};
use super::shapes::{Role, holder};
use super::{Book, comments, transition, words};
use crate::ids;

/// Виды заполнителей слайда: заголовок и содержимое.
const TITLE: u8 = 0x0D;
const BODY: u8 = 0x0E;
/// Колонтитул хранится строкой не длиннее этого.
const MAX_FOOTER: usize = 250;
/// Страница заметок: семь с половиной на десять дюймов.
pub const NOTES_SIZE: (i32, i32) = (4320, 5760);
/// Вид текста заметок.
const NOTES_TEXT: u16 = 2;

/// Вид слайда по его заполнителям.
fn kind(has_title: bool, has_body: bool) -> u32 {
    match (has_title, has_body) {
        (true, true) => 1,
        (true, false) => 7,
        (false, true) => 15,
        (false, false) => 16,
    }
}

/// Записанная страница и сведения для списка слайдов.
pub struct Written {
    pub data: Vec<u8>,
    /// Сколько заполнителей с текстом и есть ли другие фигуры.
    pub texts: u32,
    pub has_more: bool,
    /// Текст слайда для сверки.
    pub said: String,
}

impl Book<'_> {
    /// `notes` — номер страницы заметок или ноль.
    pub fn slide(&mut self, index: usize, slide: &Slide, sheet: &Sheet, notes: u32) -> Written {
        let deck = self.deck;
        let theme = deck.theme(slide).into_owned();
        let has_own_colors = theme != sheet.theme;
        let mut page = Page::new(self, sheet, theme, index + 1);
        let mut shapes = Vec::new();
        let mut taken = [false; 2];
        let mut has_more = false;
        let mut shown: [Option<&Shape>; 5] = [None; 5];
        let mut order = Vec::new();
        for shape in &slide.shapes {
            let kind = shape.placeholder();
            let field = HOLDERS.iter().skip(2).position(|own| Some(own.0) == kind);
            if let Some(field) = field.map(|at| at + 2)
                && shown[field].is_none()
                && repeats(deck.layouts.get(slide.layout.0 as usize), slide, shape)
            {
                shown[field] = Some(shape);
                continue;
            }
            if shape.is_empty_holder() {
                continue;
            }
            let slot = match kind {
                Some(Placeholder::Title) => Some(0),
                Some(Placeholder::Body | Placeholder::Subtitle) => Some(1),
                _ => None,
            };
            let is_plain = shape.kind == ShapeKind::Figure;
            let slot = slot.filter(|slot| is_plain && !taken[*slot]);
            let role = slot.map(|slot| {
                taken[slot] = true;
                order.push(if slot == 0 { TITLE } else { BODY });
                Role {
                    kind: if slot == 0 { TITLE } else { BODY },
                    position: slot as u32,
                    text: slot as u16,
                    master: Some(sheet.holders[slot]).filter(|own| *own != 0),
                    field: ids::NUMBER_FIELD,
                }
            });
            has_more |= role.is_none();
            page.shape(shape, role, 0, &mut shapes);
        }
        let footers = footers(&shown, &mut page);
        let own = slide.background.as_ref();
        let fill = own.or_else(|| deck.background(slide));
        let fill = fill.map(|own| own.fill.clone()).unwrap_or_else(usual);
        let drawing = page.finish(&shapes, &fill);
        let colors = scheme(&page.theme, 1);
        let said = std::mem::take(&mut page.said);

        if slide.effects.iter().any(|effect| slide.plays(effect)) {
            self.losses.add(Loss::Animation);
        }
        order.sort_unstable();
        let flags = u16::from(slide.shows_master)
            | u16::from(!has_own_colors) << 1
            | u16::from(own.is_none()) << 2;
        let mut data = head(kind(taken[0], taken[1]), &order, sheet.id, notes, flags);
        let (change, is_rough) = transition::write(slide.transition.as_ref(), slide.hidden);
        if is_rough {
            self.losses.add(Loss::Transition);
        }
        data.put(&change);
        data.put(&footers);
        data.put(&drawing);
        data.put(&colors);
        let (tags, has_replies) = comments::write(slide);
        if has_replies {
            self.losses.add(Loss::Comment);
        }
        data.put(&tags);
        Written {
            data: container(ids::SLIDE, 0, &data),
            texts: order.len() as u32,
            has_more,
            said,
        }
    }

    /// Страница заметок. Без слайда это образец таких страниц.
    pub fn notes(&mut self, sheet: &Sheet, slide: u32, text: &str) -> Vec<u8> {
        let (image, body) = match slide {
            0 => (5, 6),
            _ => (0x0B, 0x0C),
        };
        let mut page = Page::new(self, sheet, sheet.theme.clone(), 1);
        let mut shapes = Vec::new();
        let place = |x: i32, y: i32, width: i32, height: i32| {
            let emu = |own: i32| i64::from(own) * 3175 / 2;
            Frame::new(emu(x), emu(y), emu(width), emu(height))
        };
        // Прямоугольник и надпись без заливки и линии.
        let drawn = |kind: u16| {
            let mut own = Drawn {
                kind,
                flags: 0xA00,
                ..Drawn::default()
            };
            own.table.flag(ro_odraw::id::FILL_FLAGS, 4, false);
            own.table.flag(ro_odraw::id::LINE_FLAGS, 3, false);
            own
        };
        let extra = Extra {
            data: holder(image, 0),
            text: Vec::new(),
        };
        let frame = place(720, 432, 2880, 2160);
        page.add(&drawn(1), &frame, false, &extra, &mut shapes);
        let extra = Extra {
            data: holder(body, 1),
            text: words::plain(NOTES_TEXT, text),
        };
        let frame = place(576, 2736, 3168, 2592);
        page.add(&drawn(202), &frame, false, &extra, &mut shapes);
        let drawing = page.finish(&shapes, &usual());
        let mut own = Vec::new();
        own.put_u32(slide);
        own.put_u16(if slide == 0 { 0 } else { 7 });
        own.put_u16(0);
        let mut data = versioned(1, ids::NOTES_ATOM, 0, &own);
        data.put(&drawing);
        data.put(&scheme(&sheet.theme, 1));
        container(ids::NOTES, 0, &data)
    }
}

/// Колонтитул стоит там же, где у макета, и образец покажет его сам.
fn repeats(layout: Option<&ro_slides::Layout>, slide: &Slide, shape: &Shape) -> bool {
    let layout = layout.filter(|_| slide.shows_master);
    let mut below = layout.into_iter().flat_map(|layout| &layout.page.shapes);
    let known = below.find(|known| known.placeholder() == shape.placeholder());
    let is_number = shape.placeholder() == Some(Placeholder::SlideNumber);
    let mut runs = shape.text.iter().flatten().flat_map(|line| &line.runs);
    if runs.clone().any(|r| r.date_format.is_some())
        && (shape.placeholder() != Some(Placeholder::Date) || runs.clone().count() != 1)
    {
        return false;
    }
    let has_number = runs.any(|run| run.is_number);
    let text = shape.plain_text();
    let text = text.trim();
    let is_short = !text.contains('\n') && text.encode_utf16().count() <= MAX_FOOTER;
    !text.is_empty()
        && is_short
        && is_number == has_number
        && (!is_number || text.parse::<u32>().is_ok())
        && known.is_some_and(|known| known.frame == shape.frame)
}

/// Что показывать внизу слайда: дата, колонтитул и номер.
fn footers(shown: &[Option<&Shape>; 5], page: &mut Page) -> Vec<u8> {
    let [_, _, date, text, number] = shown;
    let index = date.and_then(|shape| {
        shape
            .text
            .iter()
            .flatten()
            .flat_map(|line| &line.runs)
            .find_map(|r| r.date_format)
    });
    let date = date.filter(|_| index.is_none()).map(|own| own.plain_text());
    if let Some(index) = index {
        super::date_mark(&mut page.said, index);
    }
    let text = text.map(|own| own.plain_text());
    page.said += date.as_deref().unwrap_or_default();
    page.said += text.as_deref().unwrap_or_default();
    if number.is_some() {
        page.said += &page.number.to_string();
    }
    let flags = u16::from(date.is_some() || index.is_some())
        | u16::from(index.is_some()) << 1
        | u16::from(date.is_some()) << 2
        | u16::from(number.is_some()) << 3
        | u16::from(text.is_some()) << 5;
    let mut data = Vec::new();
    data.put_u16(u16::from(index.unwrap_or_default()));
    data.put_u16(flags);
    let mut output = atom(ids::FOOTERS_ATOM, 0, &data);
    if let Some(date) = &date {
        output.put(&string(0, date, MAX_FOOTER));
    }
    if let Some(text) = &text {
        output.put(&string(2, text, MAX_FOOTER));
    }
    container(ids::FOOTERS, 0, &output)
}
