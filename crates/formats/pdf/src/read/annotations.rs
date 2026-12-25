//! Пометки страницы.

mod report;

use hayro_interpret::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, Rect, String};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo;
use ro_pdf::{Annotation, AnnotationId, AnnotationKind, Body, Ink, Point, TextBox};

use super::geometry::{bounds, to_page};
use super::string::decode;
use crate::write::{OWN_INK, OWN_TEXT};

/// Ссылки, поля форм и всплывающие окна пометками не считаются: ими управляют
/// другие части файла.
const SERVICE: [&str; 3] = ["Link", "Widget", "Popup"];

pub(super) fn read(page: &Page<'_>, next: &mut u32) -> Vec<Annotation> {
    let Some(list) = page.raw().get::<Array<'_>>("Annots") else {
        return Vec::new();
    };
    let transform = to_page(page);
    let mut output = Vec::new();
    // Повторные ссылки на большие массивы не должны раздувать модель страницы.
    let mut ink_budget = 10 * Ink::MAX_POINTS;
    for (raw, dict) in list.raw_iter().zip(resolved(&list)) {
        let Some(dict) = dict else { continue };
        let subtype = dict.get::<Name<'_>>("Subtype");
        let subtype = subtype.as_ref().map_or("", Name::as_str);
        if SERVICE.contains(&subtype) {
            continue;
        }
        let origin = match raw {
            MaybeRef::Ref(id) => u16::try_from(id.gen_number)
                .ok()
                .map(|at| (id.obj_number, at)),
            MaybeRef::NotRef(_) => None,
        };
        let kind = match subtype {
            // Пометку внутри самой страницы нельзя заменить отдельным объектом.
            _ if origin.is_none() => AnnotationKind::Other,
            "Highlight" => AnnotationKind::Highlight,
            "Square" => AnnotationKind::Rectangle,
            "Text" => AnnotationKind::Note,
            "Stamp" => AnnotationKind::Stamp,
            "Underline" => AnnotationKind::Underline,
            "StrikeOut" => AnnotationKind::Strikeout,
            "FreeText" => AnnotationKind::TextBox,
            "Ink" => AnnotationKind::Ink,
            "Redact" => AnnotationKind::Redaction,
            _ => AnnotationKind::Other,
        };
        let rect = dict.get::<Rect>("Rect").unwrap_or(Rect::ZERO);
        let rect = kurbo::Rect::new(rect.x0, rect.y0, rect.x1, rect.y1);
        let text = |key: &str| {
            let value = dict.get::<String<'_>>(key);
            value
                .map(|value| decode(value.as_bytes()))
                .unwrap_or_default()
        };
        let (mut color, mut body) = (color(&dict), Body::Plain);
        if kind == AnnotationKind::TextBox {
            let (letters, size) = text_style(&text("DA"));
            color = letters;
            // Формат отдельных слов другой программы новый рисунок потерял бы.
            let is_own = text("NM").starts_with(OWN_TEXT) && !dict.contains_key("RC");
            if let Some(size) = size.filter(|_| is_own) {
                let mut style = lettering(transform, &dict, size);
                if dict.get::<i32>("F") == Some(4)
                    && !dict.contains_key("Popup")
                    && !dict.contains_key("IRT")
                {
                    style.page_number = text("RustOfficePageNumber").parse().ok();
                }
                body = Body::Text(style);
            }
        }
        let rect = bounds(transform, rect);
        if kind == AnnotationKind::Ink
            && text("NM").starts_with(OWN_INK)
            && dict.get::<i32>("F") == Some(4)
            && let Some(data) = drawing(transform, &dict, &rect, &mut ink_budget)
        {
            body = Body::Ink(data);
        }
        output.push(Annotation {
            id: AnnotationId(*next),
            kind,
            rect,
            contents: text("Contents"),
            author: text("T"),
            color,
            body,
            origin,
        });
        *next += 1;
    }
    output
}

/// Словари в том же порядке, что и сырые элементы массива.
pub(crate) fn resolved<'a>(list: &Array<'a>) -> impl Iterator<Item = Option<Dict<'a>>> + use<'a> {
    list.iter::<Object<'a>>().map(Object::into_dict)
}

fn color(dict: &Dict<'_>) -> [u8; 3] {
    let parts: Vec<f32> = dict
        .get::<Array<'_>>("C")
        .map(|list| list.iter::<f32>().take(4).collect())
        .unwrap_or_default();
    rgb(&parts).unwrap_or([255, 224, 102])
}

pub(crate) fn rgb(parts: &[f32]) -> Option<[u8; 3]> {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    match *parts {
        [gray] => Some([byte(gray); 3]),
        [r, g, b] => Some([byte(r), byte(g), byte(b)]),
        [c, m, y, k] => Some([c, m, y].map(|part| byte((1.0 - part) * (1.0 - k)))),
        _ => None,
    }
}

/// Цвет и кегль из строки оформления надписи вида `0 g /Helv 12 Tf`.
pub(crate) fn text_style(text: &str) -> ([u8; 3], Option<f32>) {
    let (mut color, mut size) = ([0; 3], None);
    let mut numbers: Vec<f32> = Vec::new();
    for word in text.split_whitespace() {
        if let Ok(number) = word.parse() {
            numbers.push(number);
            continue;
        }
        match word {
            "g" | "rg" | "k" => color = rgb(&numbers).unwrap_or(color),
            "Tf" => size = numbers.last().copied().filter(|size| *size > 0.0),
            // Имя шрифта стоит перед кеглем.
            _ => {}
        }
        numbers.clear();
    }
    (color, size)
}

/// Кегль и поворот надписи в координатах страницы.
fn lettering(transform: kurbo::Affine, dict: &Dict<'_>, size: f32) -> TextBox {
    let (turns, unit) = quarters(transform, dict.get::<i32>("Rotate").unwrap_or(0));
    TextBox {
        page_number: None,
        size: size * unit,
        turns,
    }
}

/// Четверти поворота строки на странице и длина единицы файла в пунктах.
/// Угол в файле считается против часовой стрелки.
pub(super) fn quarters(transform: kurbo::Affine, angle: i32) -> (u8, f32) {
    let angle = f64::from(angle).to_radians();
    let zero = transform * kurbo::Point::ZERO;
    let way = transform * kurbo::Point::new(angle.cos(), angle.sin()) - zero;
    let quarters = way.y.atan2(way.x) / std::f64::consts::FRAC_PI_2;
    let turns = (quarters.round() as i64).rem_euclid(4) as u8;
    (turns, way.hypot() as f32)
}

/// Восстанавливаем только свои линии с целой геометрией. Чужой рисунок
/// может совершенно иначе соединять точки или быть растянутым по рамке.
fn drawing(
    transform: kurbo::Affine,
    dict: &Dict<'_>,
    rect: &ro_pdf::Rect,
    budget: &mut usize,
) -> Option<Ink> {
    let width = dict.get::<Dict<'_>>("BS")?.get::<f32>("W")? * quarters(transform, 0).1;
    if !(0.24..=40.01).contains(&width) {
        return None;
    }
    let list = dict.get::<Array<'_>>("InkList")?;
    let mut strokes = Vec::new();
    let mut left = Ink::MAX_POINTS;
    for raw in list.iter::<Object<'_>>() {
        let Object::Array(array) = raw else {
            return None;
        };
        let mut values = array.iter::<Object<'_>>();
        let mut stroke = Vec::new();
        while let Some(x) = values.next() {
            *budget = budget.checked_sub(1)?;
            left = left.checked_sub(1)?;
            let x = f64::from(x.into_f32()?);
            let y = f64::from(values.next()?.into_f32()?);
            let p = transform * kurbo::Point::new(x, y);
            let point = Point {
                x: p.x as f32,
                y: p.y as f32,
            };
            if !point.x.is_finite() || !point.y.is_finite() || !rect.contains(point) {
                return None;
            }
            stroke.push(point);
        }
        if stroke.is_empty() {
            return None;
        }
        strokes.push(stroke);
    }
    let opacity = if dict.contains_key("CA") {
        let alpha = dict.get::<f32>("CA")?;
        if !(0.01..=1.).contains(&alpha) {
            return None;
        }
        (alpha * 100.).round() as u8
    } else {
        100
    };
    let ink = Ink {
        strokes,
        width,
        opacity,
    };
    let area = ink.bounds()?;
    let shifts = [
        area.x - rect.x,
        area.y - rect.y,
        area.width - rect.width,
        area.height - rect.height,
    ];
    shifts.iter().all(|d| d.abs() < 0.02).then_some(ink)
}
