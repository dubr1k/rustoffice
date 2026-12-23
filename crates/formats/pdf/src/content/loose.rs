//! Строка и изображение, которым тесно в прежней вырезке. Они записываются
//! заново там, где вырезка уже не действует, со своим цветом и шрифтом.

use hayro_interpret::kurbo::{Affine, Rect};

use super::plan::{self, Piece};
use super::show::{digits, paint};
use super::state::{State, Walker};
use super::trace::Trace;
use super::{Obstacle, Part, reason};

/// Место после оператора, где область видна целиком: байт потока, состояние
/// графики и то, что нужно закрыть перед вставкой.
pub(super) struct Opening {
    pub at: usize,
    pub place: Affine,
    pub closing: Vec<u8>,
}

fn cut() -> Obstacle {
    reason(
        "новое место закрыто вырезкой страницы",
        "the new place is hidden by a clip of the page",
    )
}

pub(super) fn opening(
    trace: &Trace<'_>,
    layer: usize,
    after: usize,
    area: &Rect,
) -> Result<Opening, Obstacle> {
    let own = &trace.layers[layer];
    let mut walker = Walker::new(own.start.clone());
    let is_seen = |state: &State| plan::contains(&state.clip.inflate(1.0, 1.0), area);
    for (index, operator) in own.operators.iter().enumerate() {
        if index > after && walker.is_free() && is_seen(&walker.state) {
            return Ok(Opening {
                at: operator.start,
                place: walker.state.place,
                closing: Vec::new(),
            });
        }
        walker.step(&own.data, index, operator, &own.resources);
    }
    if !is_seen(&own.start) {
        return Err(cut());
    }
    let mut closing = Vec::new();
    if walker.state.is_text {
        closing.extend_from_slice(b"ET ");
    }
    closing.extend(b"Q ".repeat(walker.saved.len()));
    // Незакрытая матрица без `q` продолжает действовать и в конце потока.
    let base = walker.saved.first().unwrap_or(&walker.state);
    if !is_seen(base) {
        return Err(cut());
    }
    Ok(Opening {
        at: own.data.len(),
        place: base.place,
        closing,
    })
}

/// Перевод координат страницы в координаты потока.
pub(super) fn inverse(place: Affine) -> Result<Affine, Obstacle> {
    let turn = place.determinant();
    match turn.is_finite() && turn.abs() > 1e-12 {
        true => Ok(place.inverse()),
        false => Err(reason(
            "координаты страницы вырождены",
            "the page coordinates are degenerate",
        )),
    }
}

pub(super) fn matrix(place: Affine) -> String {
    let [a, b, c, d, e, f] = place.as_coeffs();
    format!("{a:.6} {b:.6} {c:.6} {d:.6} {e:.4} {f:.4}")
}

/// Начало отдельной записи: прежний вид и цвет.
pub(super) fn begin(state: &State, opening: &Opening) -> Result<Vec<u8>, Obstacle> {
    let (Some(fill), Some(stroke)) = (&state.fill, &state.stroke) else {
        return Err(cut());
    };
    let mut output = opening.closing.clone();
    output.extend_from_slice(b"q ");
    output.extend_from_slice(&state.looks);
    output.extend_from_slice(&fill.bytes("0 g "));
    output.extend_from_slice(&stroke.bytes("0 G "));
    Ok(output)
}

/// Записывает строку по буквам: у каждой своя матрица.
pub(super) fn line(trace: &Trace<'_>, layer: usize, pieces: &[Piece]) -> Result<Part, Obstacle> {
    let shown = pieces.iter().map(|piece| &trace.letters[piece.host]);
    let last = shown.clone().map(|shown| shown.operator).max();
    let first = shown.min_by_key(|shown| shown.operator);
    let (Some(first), Some(last)) = (first, last) else {
        return Err(cut());
    };
    let opening = opening(trace, layer, last, &plan::reach(trace, pieces))?;
    let back = inverse(opening.place)?;
    let mut output = begin(trace.state(first), &opening)?;
    output.extend_from_slice(b"BT 0 Tc 0 Tw 0 Ts ");
    for piece in pieces {
        let shown = &trace.letters[piece.host];
        let state = trace.state(shown);
        let Some((font, size)) = &state.font else {
            return Err(cut());
        };
        let (font, code) = match &piece.fresh {
            Some(fresh) => (&fresh.font, fresh.code.clone()),
            None => (font, super::show::code(trace, shown)?),
        };
        if let Some(color) = piece.color {
            output.extend_from_slice(paint(color, state.mode).as_bytes());
        } else {
            let (Some(fill), Some(stroke)) = (&state.fill, &state.stroke) else {
                return Err(cut());
            };
            output.extend_from_slice(&fill.bytes("0 g "));
            output.extend_from_slice(&stroke.bytes("0 G "));
        }
        output.extend_from_slice(font);
        let place = back * plan::text_place(state, piece.at);
        let code: String = code.iter().map(|byte| format!("{byte:02X}")).collect();
        let text = format!(
            " {} Tf {} Tz {} Tr {} Tm <{code}> Tj ",
            digits(size * piece.scale),
            digits(state.stretch * 100.0),
            state.mode,
            matrix(place),
        );
        output.extend_from_slice(text.as_bytes());
    }
    output.extend_from_slice(b"ET Q");
    Ok((opening.at..opening.at, output))
}
