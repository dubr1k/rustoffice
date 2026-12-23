//! Кадры переходов, в которых слайды двигаются в пространстве.

use std::f64::consts::PI;

use ro_slides::{Direction, Space};

use crate::mask::Area;
use crate::sheet::{Axis, Sheet};
use crate::transition::{Frame, Layer, smooth};

/// На столько слайды отступают вглубь на середине пути.
const BACK: f64 = 0.25;

/// Кадр на доле `share` перехода.
pub(crate) fn frame(kind: Space, share: f64) -> Frame {
    let way = smooth(share);
    // Ноль на концах пути, единица на середине.
    let middle = (share * PI).sin();
    match kind {
        Space::Cube(side) => pair(prism(side, way, middle, false)),
        Space::Room(side) => pair(prism(side, way, middle, true)),
        Space::Rotate(side) => content(prism(side, way, middle, false), share),
        Space::Orbit(side) => content(prism(side, way, middle, true), share),
        Space::Doors { is_vertical } => Frame {
            old: Some(standing(leaves(is_vertical, way))),
            new: Some(standing(vec![Sheet::flat((0.0, 0.0, way - 1.0))])),
            is_old_above: true,
            ..Frame::default()
        },
        Space::Window { is_vertical } => Frame {
            old: Some(standing(vec![Sheet::flat((0.0, 0.0, -way))])),
            new: Some(standing(leaves(is_vertical, 1.0 - way))),
            ..Frame::default()
        },
        Space::Gallery(side) => {
            let (x, _) = side.shift();
            let at = |place: f64| Sheet::flat((x * place * 1.15, 0.0, -BACK * 1.6 * middle));
            pair((at(way), at(way - 1.0)))
        }
        Space::Conveyor(side) => {
            let (x, _) = side.shift();
            let at = |place: f64| Sheet {
                angle: -x * 25.0 * middle,
                ..Sheet::flat((x * place * 1.05, 0.0, -BACK * middle))
            };
            pair((at(way), at(way - 1.0)))
        }
        Space::Ferris(side) => {
            let (x, _) = side.shift();
            // Кабина идёт по кругу, но не наклоняется.
            let at = |place: f64| {
                let (sin, cos) = (place * 65.0).to_radians().sin_cos();
                Sheet::flat((x * sin * 1.25, (1.0 - cos) * 1.6, 0.0))
            };
            pair((at(way), at(way - 1.0)))
        }
        Space::Switch(side) => {
            let (x, _) = side.shift();
            let old = Sheet::flat((x * 0.6 * middle, 0.0, -way));
            let new = Sheet::flat((-x * 0.6 * middle, 0.0, way - 1.0));
            Frame {
                is_old_above: share < 0.5,
                ..pair((old, new))
            }
        }
        Space::Flip(side) => {
            let (x, _) = side.shift();
            let at = |angle: f64| Sheet {
                angle: x * angle,
                ..Sheet::flat((0.0, 0.0, -BACK * middle))
            };
            pair((at(180.0 * way), at(180.0 * (way - 1.0))))
        }
        Space::Pan(side) => {
            let (x, y) = side.shift();
            let at = |place: f64| Sheet::flat((x * place, y * place, 0.0));
            content((at(way), at(way - 1.0)), share)
        }
        Space::FlyThrough { is_out, has_bounce } => {
            let far = if is_out { -1.0 } else { 1.0 };
            let arrived = match has_bounce {
                true => bounced(share),
                false => way,
            };
            let mut frame = content(
                (
                    Sheet::flat((0.0, 0.0, far * way)),
                    Sheet::flat((0.0, 0.0, far * (arrived - 1.0))),
                ),
                share,
            );
            fade(&mut frame, share);
            frame
        }
        Space::Warp { is_out } => {
            let far = if is_out { -0.6 } else { 0.6 };
            let mut frame = pair((
                Sheet::flat((0.0, 0.0, far * way)),
                Sheet::flat((0.0, 0.0, far * (way - 1.0))),
            ));
            fade(&mut frame, share);
            frame
        }
        Space::Reveal {
            side,
            through_black,
        } => reveal(side, through_black, share),
        Space::Flash => Frame {
            old: (share < FLASH).then(Layer::default),
            new: (share >= FLASH).then(Layer::default),
            flash: match share < FLASH {
                true => share / FLASH,
                false => (1.0 - share) / (1.0 - FLASH),
            },
            ..Frame::default()
        },
    }
}

/// Доля перехода, на которой вспышка закрывает весь слайд.
const FLASH: f64 = 0.2;

fn standing(sheets: Vec<Sheet>) -> Layer {
    Layer {
        sheets,
        ..Layer::default()
    }
}

fn pair((old, new): (Sheet, Sheet)) -> Frame {
    Frame {
        old: Some(standing(vec![old])),
        new: Some(standing(vec![new])),
        ..Frame::default()
    }
}

/// Движется только содержимое, фоны сменяются на месте.
fn content(sheets: (Sheet, Sheet), share: f64) -> Frame {
    Frame {
        paper: Some(share),
        ..pair(sheets)
    }
}

/// Прежний слайд исчезает в первой половине пути, новый проявляется во второй.
fn fade(frame: &mut Frame, share: f64) {
    if let Some(old) = &mut frame.old {
        old.opacity = (1.0 - share * 1.6).clamp(0.0, 1.0);
    }
    if let Some(new) = &mut frame.new {
        new.opacity = (share * 1.6 - 0.2).clamp(0.0, 1.0);
    }
}

/// Прежний и новый слайд на соседних гранях. `is_inside` — зритель внутри.
fn prism(side: Direction, way: f64, middle: f64, is_inside: bool) -> (Sheet, Sheet) {
    let (x, y) = side.shift();
    let (axis, sign) = match y == 0.0 {
        true => (Axis::Vertical, x),
        false => (Axis::Horizontal, y),
    };
    // Изнутри грань за осью, поэтому для того же движения угол обратный.
    let (sign, depth) = match is_inside {
        true => (-sign, 0.5),
        false => (sign, -0.5),
    };
    let back = if is_inside { 0.0 } else { -BACK * middle };
    let at = |share: f64| Sheet {
        axis,
        angle: sign * 90.0 * share,
        pivot: (0.0, depth),
        ..Sheet::flat((0.0, 0.0, back))
    };
    (at(way), at(way - 1.0))
}

/// Две створки, открытые на долю `way`. Открываясь, они проходят мимо зрителя.
fn leaves(is_vertical: bool, way: f64) -> Vec<Sheet> {
    let halves = match is_vertical {
        true => [Area::new(0.0, 0.0, 0.5, 1.0), Area::new(0.5, 0.0, 1.0, 1.0)],
        false => [Area::new(0.0, 0.0, 1.0, 0.5), Area::new(0.0, 0.5, 1.0, 1.0)],
    };
    let axis = match is_vertical {
        true => Axis::Vertical,
        false => Axis::Horizontal,
    };
    let sides = [(-0.5, 1.0), (0.5, -1.0)];
    let leaf = |(area, (hinge, sign)): (Area, (f64, f64))| Sheet {
        area,
        axis,
        angle: sign * 90.0 * way,
        pivot: (hinge, 0.0),
        shift: (0.0, 0.0, way),
    };
    halves.into_iter().zip(sides).map(leaf).collect()
}

fn reveal(side: Direction, through_black: bool, share: f64) -> Frame {
    let (x, _) = side.shift();
    let layer = |place: f64, opacity: f64| {
        Some(Layer {
            shift: (x * place * 0.08, 0.0),
            opacity: opacity.clamp(0.0, 1.0),
            ..Layer::default()
        })
    };
    let way = smooth(share);
    match through_black {
        true => Frame {
            old: layer(way, 1.0 - share * 2.0).filter(|_| share < 0.5),
            new: layer(way - 1.0, share * 2.0 - 1.0).filter(|_| share >= 0.5),
            ..Frame::default()
        },
        false => Frame {
            old: layer(way, 1.0),
            new: layer(way - 1.0, share),
            ..Frame::default()
        },
    }
}

/// Движение с небольшим перелётом и возвратом.
fn bounced(share: f64) -> f64 {
    let left = share - 1.0;
    let over = 1.7;
    1.0 + left * left * ((over + 1.0) * left + over)
}
