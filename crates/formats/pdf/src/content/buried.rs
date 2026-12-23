//! Содержимое, до которого вырезание не дотягивается: узоры и маски
//! прозрачности хранят картинку отдельно от страницы.

use hayro_interpret::hayro_syntax::object::{Dict, Stream};
use hayro_interpret::hayro_syntax::page::Resources;
use hayro_interpret::kurbo::{Affine, Rect};

use super::state::{Ink, Walker};
use super::trace::Layer;
use super::{Obstacle, reason};
use crate::syntax::{operators, plain_name};

pub(super) fn inside_pattern() -> Obstacle {
    reason(
        "содержимое области входит в узор, маску прозрачности или слишком глубоко вложено",
        "the content of the area is a part of a pattern or a transparency mask, or is nested too deep",
    )
}

/// Есть ли в потоке текст или изображения. Одни контуры — это фон.
fn has_content(stream: &Stream<'_>) -> bool {
    let Ok(data) = stream.decoded_data() else {
        return true;
    };
    let shown = operators(&data);
    shown.iter().any(|operator| {
        let name = operator.name(&data);
        matches!(name, b"Tj" | b"TJ" | b"'" | b"\"" | b"Do" | b"BI")
    })
}

/// Закрашен ли контур узором с текстом или изображением.
pub(super) fn is_pattern(ink: Option<&Ink>, own: &Resources<'_>) -> bool {
    // Цвет задан снаружи, и узнать узор не по чему.
    let Some(ink) = ink else { return true };
    let Some(name) = ink.pattern() else {
        return false;
    };
    let stream = own.patterns.get::<Stream<'_>>(name);
    stream.is_some_and(|stream| has_content(&stream))
}

/// Маски прозрачности с текстом или изображением, которые заходят в области.
pub(super) fn masks(layer: &Layer<'_>, areas: &[Rect]) -> Result<(), Obstacle> {
    let mut walker = Walker::new(layer.start.clone());
    for (index, operator) in layer.operators.iter().enumerate() {
        walker.step(&layer.data, index, operator, &layer.resources);
        if operator.name(&layer.data) != b"gs" {
            continue;
        }
        let operands = operator.operands(&layer.data);
        let look = operands.first().map(|name| plain_name(name));
        let look = look.and_then(|name| layer.resources.ext_g_states.get::<Dict<'_>>(name));
        let mask = look.and_then(|look| look.get::<Dict<'_>>("SMask"));
        let Some(group) = mask.and_then(|mask| mask.get::<Stream<'_>>("G")) else {
            continue;
        };
        let matrix = group.dict().get::<[f64; 6]>("Matrix");
        let place = walker.state.place * matrix.map_or(Affine::IDENTITY, Affine::new);
        let bounds = group.dict().get::<[f64; 4]>("BBox");
        let is_near = bounds.is_none_or(|[x0, y0, x1, y1]| {
            let bounds = place.transform_rect_bbox(Rect::from_points((x0, y0), (x1, y1)));
            areas.iter().any(|area| area.overlaps(bounds))
        });
        if is_near && has_content(&group) {
            return Err(inside_pattern());
        }
    }
    Ok(())
}
