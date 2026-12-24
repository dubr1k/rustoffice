//! Заливка, линия и тень фигуры.

use ro_codecs::bytes::Bytes;
use ro_shapes::{
    Arrow, ArrowKind, Color, ColorChange, Crop, Dash, Effects, Fill, Gradient, GradientKind, Line,
    Look, Shadow, Stop, Tone,
};

use crate::path::elements;
use crate::{Properties, Shape, id};

const WHITE: u32 = 0x00FF_FFFF;
const BLACK: u32 = 0;
/// Толщина линии, если она не записана: три четверти пункта.
const WIDTH: i64 = 9525;

/// Что о цветах и картинках знает сам документ.
pub trait Paint {
    /// Цвет схемы или палитры документа.
    fn scheme(&self, index: u8) -> Option<[u8; 3]>;

    /// Имя картинки из хранилища.
    fn picture(&self, number: u32) -> Option<String>;
}

/// Системные цвета Windows по умолчанию.
fn system(index: u16) -> [u8; 3] {
    match index {
        0x05 | 0x09 | 0x0E | 0x14 | 0x18 => [0xFF; 3],
        0x0F | 0x04 | 0x16 | 0x0A | 0x0B => [0xD4, 0xD0, 0xC8],
        0x0C | 0x10 | 0x11 => [0x80; 3],
        0x0D | 0x02 => [0x0A, 0x24, 0x6A],
        _ => [0; 3],
    }
}

/// Цвет из записи. Цвет бывает задан через другой цвет той же фигуры.
fn color(value: u32, own: &Properties, paint: &dyn Paint) -> [u8; 3] {
    color_within(value, own, paint, 0)
}

fn color_within(value: u32, own: &Properties, paint: &dyn Paint, depth: u8) -> [u8; 3] {
    let [red, green, blue, kind] = value.to_le_bytes();
    if kind == 0xFF {
        return [0; 3];
    }
    if kind & 0x08 != 0 {
        return paint.scheme(red).unwrap_or_default();
    }
    if kind & 0x10 == 0 {
        return [red, green, blue];
    }
    let index = u16::from_le_bytes([red, green]);
    let named = |name: u16, default: u32| match depth {
        0 => color_within(own.number(name).unwrap_or(default), own, paint, 1),
        _ => [0; 3],
    };
    let base = match index & 0xFF {
        0xF0 | 0xF7 => named(id::FILL_COLOR, WHITE),
        0xF1 | 0xF2 => named(id::LINE_COLOR, BLACK),
        0xF3 => named(id::SHADOW_COLOR, 0x0080_8080),
        0xF5 => named(id::FILL_BACK, WHITE),
        0xF6 => [0xFF; 3],
        _ => system(index & 0xFF),
    };
    let share = f64::from(blue) / 255.0;
    let change = |part: u8| -> u8 {
        let own = f64::from(part);
        let changed = match index >> 8 & 0x0F {
            1 => own * share,
            2 => 255.0 - (255.0 - own) * share,
            3 => own + f64::from(blue),
            4 => own - f64::from(blue),
            5 => f64::from(blue) - own,
            6 => {
                if part < blue {
                    0.0
                } else {
                    255.0
                }
            }
            _ => own,
        };
        let changed = changed.round().clamp(0.0, 255.0) as u8;
        if index & 0x2000 != 0 {
            255 - changed
        } else {
            changed
        }
    };
    base.map(change)
}

fn shade(own: &Properties, paint: &dyn Paint, value: u32, opacity: u16) -> Color {
    let color = Color::rgb(self::color(value, own, paint));
    match own.fraction(opacity) {
        Some(share) if share < 1.0 => {
            color.with(ColorChange::Alpha, (share.max(0.0) * 100_000.0) as i32)
        }
        _ => color,
    }
}

/// Цвет линии: им же рисуют рамку вокруг картинки.
pub fn line_color(own: &Properties, paint: &dyn Paint) -> [u8; 3] {
    color(own.number(id::LINE_COLOR).unwrap_or(BLACK), own, paint)
}

fn stops(own: &Properties, paint: &dyn Paint, front: Color, back: Color) -> Vec<Stop> {
    let focus = own.signed(id::FILL_FOCUS).unwrap_or(0).clamp(-100, 100);
    let known = own.data(id::FILL_STOPS).map(|data| {
        let stops = elements(data).into_iter().filter_map(|item| {
            let mut input = Bytes::new(item);
            let color = Color::rgb(self::color(input.u32()?, own, paint));
            let at = f64::from(input.i32()?) / 65_536.0;
            Some(Stop {
                at: (at.clamp(0.0, 1.0) * 100_000.0) as u32,
                color,
            })
        });
        stops.collect::<Vec<Stop>>()
    });
    if let Some(mut stops) = known.filter(|stops| stops.len() > 1) {
        if focus == 0 {
            for stop in &mut stops {
                stop.at = 100_000 - stop.at;
            }
            stops.reverse();
        }
        return stops;
    }
    // Второй цвет стоит в точке фокуса, первый — на концах.
    let (outer, inner) = if focus < 0 {
        (back, front)
    } else {
        (front, back)
    };
    let at = focus.unsigned_abs() * 1000;
    let stop = |at: u32, color: &Color| Stop {
        at,
        color: color.clone(),
    };
    let mut output = Vec::new();
    if at > 0 {
        output.push(stop(0, &outer));
    }
    output.push(stop(at, &inner));
    if at < 100_000 {
        output.push(stop(100_000, &outer));
    }
    output
}

impl Shape<'_> {
    /// Заливка фигуры. У линий её нет.
    pub fn fill(&self, paint: &dyn Paint) -> Fill {
        match self.properties.flag(id::FILL_FLAGS, 4) {
            Some(false) => Fill::None,
            _ if matches!(self.kind, 20 | 32..=40) => Fill::None,
            _ => self.background(paint),
        }
    }

    /// Заливка без проверки того, показана ли она: так записан фон страницы.
    pub fn background(&self, paint: &dyn Paint) -> Fill {
        let own = &self.properties;
        let front = shade(
            own,
            paint,
            own.number(id::FILL_COLOR).unwrap_or(WHITE),
            id::FILL_OPACITY,
        );
        let back = shade(
            own,
            paint,
            own.number(id::FILL_BACK).unwrap_or(WHITE),
            id::FILL_BACK_OPACITY,
        );
        let kind = own.number(id::FILL_KIND).unwrap_or(0);
        match kind {
            1..=3 => {
                let number = own.number(id::FILL_PICTURE).unwrap_or(0);
                let Some(resource) = paint.picture(number) else {
                    return Fill::Solid(front);
                };
                let share = own.fraction(id::FILL_OPACITY).unwrap_or(1.0);
                Fill::Picture {
                    resource,
                    crop: Crop::default(),
                    is_tiled: kind != 3,
                    tone: Tone {
                        opacity: (share.clamp(0.0, 1.0) * 100_000.0) as u32,
                        ..Tone::default()
                    },
                }
            }
            4 | 7 => {
                let angle = own.fraction(id::FILL_ANGLE).unwrap_or(0.0);
                // Угол отсчитывается по часовой стрелке от перехода сверху вниз.
                let angle = (90.0 + angle).rem_euclid(360.0);
                Fill::Gradient(Gradient {
                    kind: GradientKind::Linear {
                        angle: (angle * 60_000.0) as i32,
                        scaled: kind == 7,
                    },
                    stops: stops(own, paint, front, back),
                    turns: true,
                })
            }
            5 | 6 | 8 => {
                let edge = |at: u16| own.fraction(id::FILL_FOCUS + at).unwrap_or(0.0);
                let share = |value: f64| (value.clamp(0.0, 1.0) * 100_000.0) as i32;
                let focus = [
                    share(edge(1)),
                    share(edge(2)),
                    share(1.0 - edge(3)),
                    share(1.0 - edge(4)),
                ];
                Fill::Gradient(Gradient {
                    kind: match kind {
                        5 => GradientKind::Rectangle { focus },
                        6 => GradientKind::Shape { focus },
                        _ => GradientKind::Shape { focus: [50_000; 4] },
                    },
                    stops: stops(own, paint, front, back),
                    turns: true,
                })
            }
            9 => Fill::None,
            _ => Fill::Solid(front),
        }
    }

    pub fn line(&self, paint: &dyn Paint) -> Line {
        let own = &self.properties;
        // У картинки рамки нет, пока её не добавят.
        let is_drawn = own.flag(id::LINE_FLAGS, 3).unwrap_or(self.kind != 75);
        if !is_drawn {
            return Line::default();
        }
        let color = own.number(id::LINE_COLOR).unwrap_or(BLACK);
        let dash = match own.number(id::LINE_DASH).unwrap_or(0) {
            1 => Dash::SystemDash,
            2 => Dash::SystemDot,
            3 => Dash::SystemDashDot,
            4 => Dash::SystemDashDotDot,
            5 => Dash::Dot,
            6 => Dash::Dash,
            7 => Dash::LongDash,
            8 => Dash::DashDot,
            9 => Dash::LongDashDot,
            10 => Dash::LongDashDotDot,
            _ => Dash::Solid,
        };
        let arrow = |kind: u16, width: u16, length: u16| {
            let kind = match own.number(kind)? {
                1 => ArrowKind::Triangle,
                2 => ArrowKind::Stealth,
                3 => ArrowKind::Diamond,
                4 => ArrowKind::Oval,
                5 => ArrowKind::Open,
                _ => return None,
            };
            let size = |id: u16| own.number(id).unwrap_or(1).min(2) as u8;
            Some(Arrow {
                kind,
                width: size(width),
                length: size(length),
            })
        };
        Line {
            fill: Fill::Solid(shade(own, paint, color, id::LINE_OPACITY)),
            width: own.signed(id::LINE_WIDTH).map_or(WIDTH, i64::from),
            dash,
            head: arrow(id::LINE_HEAD, id::LINE_HEAD_WIDTH, id::LINE_HEAD_LENGTH),
            tail: arrow(id::LINE_TAIL, id::LINE_TAIL_WIDTH, id::LINE_TAIL_LENGTH),
            is_round: false,
        }
    }

    pub fn look(&self, paint: &dyn Paint) -> Look {
        Look {
            fill: self.fill(paint),
            line: self.line(paint),
            effects: Effects {
                shadow: self.shadow(paint),
                ..Effects::default()
            },
            solid: None,
        }
    }

    fn shadow(&self, paint: &dyn Paint) -> Option<Shadow> {
        let own = &self.properties;
        if own.flag(id::SHADOW_FLAGS, 1) != Some(true) {
            return None;
        }
        let color = own.number(id::SHADOW_COLOR).unwrap_or(0x0080_8080);
        let offset = |id: u16| f64::from(own.signed(id).unwrap_or(25_400));
        let (x, y) = (offset(id::SHADOW_X), offset(id::SHADOW_Y));
        let angle = y.atan2(x).to_degrees().rem_euclid(360.0);
        Some(Shadow {
            color: shade(own, paint, color, id::SHADOW_OPACITY),
            blur: 0,
            distance: x.hypot(y) as i64,
            angle: (angle * 60_000.0) as i32,
            scale: (100_000, 100_000),
        })
    }

    /// Сколько отрезано от картинки.
    pub fn crop(&self) -> Crop {
        let share = |id: u16| {
            let share = self.properties.fraction(id).unwrap_or(0.0);
            (share.clamp(-10.0, 1.0) * 100_000.0) as i32
        };
        Crop {
            left: share(id::CROP_LEFT),
            top: share(id::CROP_TOP),
            right: share(id::CROP_RIGHT),
            bottom: share(id::CROP_BOTTOM),
        }
    }
}
