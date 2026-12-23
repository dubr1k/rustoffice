//! Изображения страницы: удаление, новое место и замена.

use std::collections::BTreeMap;

use hayro_interpret::kurbo::{Affine, Point, Rect};
use ro_pdf::ImageEdit;

use super::loose::{Opening, begin, inverse, matrix, opening};
use super::trace::Trace;
use super::{Patch, is_near, plan, reason, refused};
use crate::PdfError;
use crate::syntax::Update;
use crate::write::picture;

fn area(rect: &ro_pdf::Rect) -> Rect {
    Rect::from_origin_size(
        (f64::from(rect.x), f64::from(rect.y)),
        (f64::from(rect.width), f64::from(rect.height)),
    )
}

/// Перенос одной области страницы в другую.
fn moved(from: Rect, to: Rect) -> Affine {
    Affine::translate(to.origin().to_vec2())
        * Affine::scale_non_uniform(to.width() / from.width(), to.height() / from.height())
        * Affine::translate(-from.origin().to_vec2())
}

pub(super) fn change(
    trace: &Trace<'_>,
    index: usize,
    edit: &ImageEdit,
    taken: &mut usize,
    patches: &mut BTreeMap<usize, Patch>,
    update: &mut Update,
) -> Result<(), PdfError> {
    let fail = |obstacle| refused(format!("i{}", index + 1), obstacle);
    let is_same = trace.areas.get(index);
    let is_same = is_same.is_some_and(|area| is_near(area, &edit.origin));
    let Some((layer, operator)) = trace.images.get(index).filter(|_| is_same).copied() else {
        return Err(fail(reason(
            "место изображения в файле не определяется",
            "the place of the image in the file is not determined",
        )));
    };
    let own = &trace.layers[layer];
    let place = own.operators[operator];
    if !matches!(place.name(&own.data), b"Do" | b"BI") {
        return Err(fail(reason(
            "изображение входит в узор или букву",
            "the image is a part of a pattern or a letter",
        )));
    }
    let patch = patches.entry(layer).or_default();
    let Some(rect) = &edit.rect else {
        patch.parts.push((place.range(), Vec::new()));
        return Ok(());
    };
    let state = &own.states[&operator];
    let (from, to) = (area(&edit.origin), area(rect));
    // Вырезка обычно повторяет рамку изображения, поэтому допуск невелик.
    let is_inside = plan::contains(&state.clip.inflate(1.0, 1.0), &to);
    let opening = match is_inside || rect == &edit.origin {
        true => Opening {
            at: place.start,
            place: state.place,
            closing: Vec::new(),
        },
        false => opening(trace, layer, operator, &to).map_err(fail)?,
    };
    let back = inverse(opening.place).map_err(fail)?;
    let is_apart = opening.at != place.start;
    let mut output = match is_apart {
        true => begin(state, &opening).map_err(fail)?,
        false => b"q ".to_vec(),
    };
    match &edit.picture {
        Some(fresh) => {
            let corners = [
                (to.x0, to.y0),
                (to.x1, to.y0),
                (to.x0, to.y1),
                (to.x1, to.y1),
            ];
            let corners = corners.map(|(x, y)| back * Point::new(x, y));
            let name = trace.free_name("RoIm", taken);
            let turn = matrix(picture::place(fresh, corners));
            output.extend_from_slice(format!("{turn} cm /{name} Do Q").as_bytes());
            let link = picture::write(fresh, update)?;
            patch.added.objects.push((name, link));
        }
        None => {
            let turn = matrix(back * moved(from, to) * state.place);
            output.extend_from_slice(format!("{turn} cm ").as_bytes());
            output.extend_from_slice(&own.data[place.range()]);
            output.extend_from_slice(b" Q");
        }
    }
    if is_apart {
        patch.parts.push((place.range(), Vec::new()));
        patch.parts.push((opening.at..opening.at, output));
    } else {
        patch.parts.push((place.range(), output));
    }
    Ok(())
}
