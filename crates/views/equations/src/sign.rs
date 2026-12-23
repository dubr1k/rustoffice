//! Знаки, которые растут вместе с содержимым: скобки, корень, надстрочные.

use egui::{Pos2, pos2};

use crate::block::Block;

/// Точек на одну кривую.
const STEPS: usize = 16;

fn curve(point: impl Fn(f32) -> Pos2) -> Vec<Pos2> {
    let step = |index| index as f32 / STEPS as f32;
    (0..=STEPS).map(|index| point(step(index))).collect()
}

/// Скобка высотой от `-up` до `down`. `None` — такой знак не растягивается.
pub(crate) fn bracket(symbol: char, up: f32, down: f32, em: f32, thin: f32) -> Option<Block> {
    let height = up + down;
    let (inset, wide) = (0.06 * em, 0.28 * em);
    let mut output = Block::strut(up, down);
    output.width = wide + 2.0 * inset;
    let is_right = matches!(symbol, ')' | ']' | '}' | '⟩' | '⌋' | '⌉');
    // Левая скобка задаётся долями ширины и высоты, правая — её отражение.
    let place = |x: f32, y: f32| {
        let x = if is_right { 1.0 - x } else { x };
        pos2(inset + wide * x, height * y - up)
    };
    let points = match symbol {
        '(' | ')' => curve(|t| {
            // Синус в конце дуги бывает чуть меньше нуля.
            let bend = (std::f32::consts::PI * t).sin().max(0.0).sqrt();
            place(1.0 - 0.8 * bend, t)
        }),
        '[' | ']' => vec![
            place(1.0, 0.0),
            place(0.3, 0.0),
            place(0.3, 1.0),
            place(1.0, 1.0),
        ],
        '⌊' | '⌋' => vec![place(0.3, 0.0), place(0.3, 1.0), place(1.0, 1.0)],
        '⌈' | '⌉' => vec![place(1.0, 0.0), place(0.3, 0.0), place(0.3, 1.0)],
        '⟨' | '⟩' => vec![place(0.9, 0.0), place(0.2, 0.5), place(0.9, 1.0)],
        '{' | '}' => {
            // Четыре дуги и прямые между ними. Концы и середина смотрят вбок,
            // этим скобка отличается от угловой.
            let turn = (0.28 * em / height).min(0.25);
            let arc = |from: (f32, f32), corner: (f32, f32), to: (f32, f32)| {
                curve(|t| {
                    let mix = |a: f32, b: f32, c: f32| {
                        let s = 1.0 - t;
                        s * s * a + 2.0 * s * t * b + t * t * c
                    };
                    let x = mix(from.0, corner.0, to.0);
                    place(x, mix(from.1, corner.1, to.1))
                })
            };
            let parts = [
                arc((1.0, 0.0), (0.5, 0.0), (0.5, turn)),
                arc((0.5, 0.5 - turn), (0.5, 0.5), (0.0, 0.5)),
                arc((0.0, 0.5), (0.5, 0.5), (0.5, 0.5 + turn)),
                arc((0.5, 1.0 - turn), (0.5, 1.0), (1.0, 1.0)),
            ];
            parts.concat()
        }
        '|' | '‖' => {
            output.width = 2.0 * inset + thin;
            let x = inset + thin / 2.0;
            let line = |x: f32| vec![pos2(x, -up), pos2(x, down)];
            if symbol == '‖' {
                output.line(line(x + 0.16 * em), thin);
                output.width += 0.16 * em;
            }
            line(x)
        }
        _ => return None,
    };
    output.line(points, thin);
    Some(output)
}

/// Знак корня слева от содержимого и черта над ним.
pub(crate) fn radical(body: Block, em: f32, thin: f32) -> Block {
    let top = body.up + 0.12 * em + thin;
    let (bottom, wide) = (body.down + 0.04 * em, 0.55 * em);
    let middle = bottom - 0.45 * (top + bottom).min(1.6 * em);
    let end = wide + body.width + 0.06 * em;
    let mut output = Block::strut(top + thin, bottom);
    output.width = end + 0.04 * em;
    let points = vec![
        pos2(0.04 * em, middle + 0.08 * em),
        pos2(0.16 * em, middle),
        pos2(0.32 * em, bottom),
        pos2(wide - 0.04 * em, -top),
        pos2(end, -top),
    ];
    output.line(points, thin);
    output.put(egui::vec2(wide, 0.0), body);
    output
}

/// Надстрочный знак над содержимым шириной `wide`. Нижний край — базовая
/// линия, начало — середина. `None` — знак рисуется шрифтом.
pub(crate) fn accent(mark: char, wide: f32, em: f32, thin: f32) -> Option<Block> {
    let (half, high) = ((0.5 * wide).clamp(0.14 * em, 0.6 * em), 0.16 * em);
    let mut output = Block::strut(high + thin, 0.0);
    let dots = |output: &mut Block, count: usize| {
        let step = 0.2 * em;
        let first = -step * (count as f32 - 1.0) / 2.0;
        for index in 0..count {
            let x = first + step * index as f32;
            output.dot(pos2(x, -0.07 * em), 0.055 * em);
        }
    };
    let line = |points: Vec<(f32, f32)>| {
        let scaled = points.into_iter().map(|(x, y)| pos2(x, -y));
        scaled.collect::<Vec<_>>()
    };
    match mark {
        '\u{302}' => output.line(line(vec![(-half, 0.0), (0.0, high), (half, 0.0)]), thin),
        '\u{30C}' => output.line(line(vec![(-half, high), (0.0, 0.0), (half, high)]), thin),
        '\u{305}' => output.line(line(vec![(-0.5 * wide, 0.0), (0.5 * wide, 0.0)]), thin),
        '\u{301}' => output.line(line(vec![(-0.06 * em, 0.0), (0.1 * em, high)]), thin),
        '\u{300}' => output.line(line(vec![(0.06 * em, 0.0), (-0.1 * em, high)]), thin),
        '\u{306}' => output.line(
            curve(|t| {
                let x = 2.0 * t - 1.0;
                pos2(0.17 * em * x, -high * x * x)
            }),
            thin,
        ),
        '\u{303}' => output.line(
            curve(|t| {
                let wave = (2.0 * std::f32::consts::PI * t).sin();
                pos2(half * (2.0 * t - 1.0), -0.5 * high - 0.4 * high * wave)
            }),
            thin,
        ),
        '\u{20D7}' => {
            let (half, head) = (half.max(0.22 * em), 0.1 * em);
            let y = 0.5 * high;
            output.line(line(vec![(-half, y), (half, y)]), thin);
            let arrow = vec![(half - head, high), (half, y), (half - head, 0.0)];
            output.line(line(arrow), thin);
        }
        '\u{307}' => dots(&mut output, 1),
        '\u{308}' => dots(&mut output, 2),
        '\u{20DB}' => dots(&mut output, 3),
        _ => return None,
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Точка, которая не является числом, убрала бы весь знак.
    #[test]
    fn brackets_are_drawn_through_real_points() {
        for symbol in "()[]{}⟨⟩⌊⌋⌈⌉|‖".chars() {
            let block = bracket(symbol, 30.0, 20.0, 12.0, 1.0).unwrap();
            let points = block.points();
            assert!(!points.is_empty());
            assert!(points.iter().all(|point| point.is_finite()), "{symbol}");
        }
        assert!(bracket('a', 1.0, 1.0, 1.0, 1.0).is_none());
    }
}
