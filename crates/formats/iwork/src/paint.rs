//! Цвета, заливки, линии и тени.

use ro_shapes::{
    Arrow, ArrowKind, Color, ColorChange, Dash, Fill, Gradient, GradientKind, Line, Shadow, Stop,
    Tone,
};

use crate::file::Message;
use crate::lost::Loss;

/// Английских метрических единиц в пункте.
const POINT: f64 = 12_700.0;

/// Цвет с прозрачностью.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub color: [u8; 3],
    /// 1 — непрозрачный.
    pub alpha: f64,
}

pub fn emu(points: f64) -> i64 {
    (points.clamp(-1e7, 1e7) * POINT).round() as i64
}

impl Ink {
    pub fn read(own: Message) -> Option<Self> {
        let part = |field: u64| own.float(field).unwrap_or(0.0).clamp(0.0, 1.0);
        let color = match own.number(1)? {
            2 => {
                let light = 1.0 - part(10);
                [7, 8, 9].map(|field| (1.0 - part(field)) * light)
            }
            3 => [part(11); 3],
            _ => [part(3), part(4), part(5)],
        };
        Some(Self {
            color: color.map(|part| (part * 255.0).round() as u8),
            alpha: own.float(6).unwrap_or(1.0).clamp(0.0, 1.0),
        })
    }

    pub fn is_clear(self) -> bool {
        self.alpha < 0.005
    }

    /// Цвет поверх белого листа: там, где прозрачности не бывает.
    pub fn flat(self) -> [u8; 3] {
        let over = |part: u8| 255.0 - (255.0 - f64::from(part)) * self.alpha;
        self.color.map(|part| over(part).round() as u8)
    }

    /// Цвет фигуры. `opacity` умножает собственную прозрачность.
    pub fn color(self, opacity: f64) -> Color {
        let alpha = (self.alpha * opacity).clamp(0.0, 1.0);
        let color = Color::rgb(self.color);
        match alpha < 0.999 {
            true => color.with(ColorChange::Alpha, (alpha * 100_000.0).round() as i32),
            false => color,
        }
    }
}

/// Кому отдать картинку заливки и потерю.
pub trait Keeper {
    /// Сохраняет приложенный файл и даёт его имя. `None` — рисунок заливки
    /// сюда не переносится.
    fn keep(&mut self, data: u64) -> Option<String>;

    fn lose(&mut self, loss: Loss);
}

/// Сплошной цвет заливки. У перехода это его первый цвет.
pub fn flat_fill(own: Message) -> Option<Ink> {
    let plain = own.message(1).and_then(Ink::read);
    let first = || Ink::read(own.message(2)?.messages(2).next()?.message(1)?);
    plain.or_else(first)
}

pub fn fill(own: Message, opacity: f64, keeper: &mut dyn Keeper) -> Fill {
    if let Some(own) = own.message(2) {
        return gradient(own, opacity);
    }
    if let Some(picture) = own.message(3) {
        let data = [6, 7]
            .into_iter()
            .find_map(|field| picture.reference(field));
        let resource = data.and_then(|data| keeper.keep(data));
        if let Some(resource) = resource {
            return Fill::Picture {
                resource,
                crop: ro_shapes::Crop::default(),
                is_tiled: picture.number(2) == Some(2),
                tone: Tone {
                    opacity: (opacity * 100_000.0).round() as u32,
                    ..Tone::default()
                },
            };
        }
        keeper.lose(Loss::Effect);
        let near = [3, 9].into_iter().find_map(|field| picture.message(field));
        return near
            .and_then(Ink::read)
            .filter(|ink| !ink.is_clear())
            .map_or(Fill::None, |ink| Fill::Solid(ink.color(opacity)));
    }
    let ink = own.message(1).and_then(Ink::read);
    ink.filter(|ink| !ink.is_clear())
        .map_or(Fill::None, |ink| Fill::Solid(ink.color(opacity)))
}

fn gradient(own: Message, opacity: f64) -> Fill {
    let opacity = opacity * own.float(3).unwrap_or(1.0).clamp(0.0, 1.0);
    let mut stops: Vec<Stop> = own
        .messages(2)
        .filter_map(|stop| {
            let at = stop.float(2).unwrap_or(0.0).clamp(0.0, 1.0);
            Some(Stop {
                at: (at * 100_000.0).round() as u32,
                color: Ink::read(stop.message(1)?)?.color(opacity),
            })
        })
        .collect();
    stops.sort_by_key(|stop| stop.at);
    match stops.len() {
        0 => return Fill::None,
        1 => return Fill::Solid(stops.remove(0).color),
        _ => {}
    }
    let is_radial = own.number(1) == Some(1);
    let kind = match is_radial {
        true => GradientKind::Circle { focus: [50_000; 4] },
        false => {
            // Угол записан в радианах против часовой стрелки, в DrawingML — по
            // часовой.
            let angle = own.message(5).and_then(|own| own.float(2)).unwrap_or(0.0);
            let angle = angle.to_degrees();
            GradientKind::Linear {
                angle: ((-angle).rem_euclid(360.0) * 60_000.0).round() as i32,
                scaled: false,
            }
        }
    };
    Fill::Gradient(Gradient {
        kind,
        stops,
        turns: false,
    })
}

/// Линия без цвета и толщины или с узором «нет» невидима.
pub fn is_drawn(own: Message) -> bool {
    let pattern = own.message(6).and_then(|own| own.number(1));
    pattern != Some(2) && own.float(2).unwrap_or(1.0) > 0.0
}

pub fn dash(own: Message) -> Dash {
    let Some(pattern) = own.message(6).filter(|own| own.number(1) == Some(0)) else {
        return Dash::Solid;
    };
    // Длины идут парами «штрих и пропуск» в толщинах линии.
    let lengths = pattern.floats(4);
    let Some(first) = lengths.first() else {
        return Dash::Solid;
    };
    let is_mixed = lengths.len() >= 4 && lengths[2] < 1.5 && *first >= 1.5;
    match *first {
        own if own < 0.5 => Dash::SystemDot,
        _ if is_mixed => Dash::DashDot,
        own if own < 1.5 => Dash::SystemDot,
        own if own < 3.5 => Dash::SystemDash,
        own if own < 6.0 => Dash::Dash,
        _ => Dash::LongDash,
    }
}

pub fn line(own: Message, opacity: f64, keeper: &mut dyn Keeper) -> Line {
    if !is_drawn(own) {
        return Line::default();
    }
    if own.has(8) {
        keeper.lose(Loss::Effect);
    }
    let Some(ink) = own.message(1).and_then(Ink::read) else {
        return Line::default();
    };
    let width = own.float(2).unwrap_or(1.0).clamp(0.0, 1000.0);
    Line {
        dash: dash(own),
        is_round: own.number(3) == Some(1),
        ..Line::solid(ink.color(opacity), emu(width))
    }
}

/// Конец линии по его имени.
pub fn arrow(own: Message) -> Option<Arrow> {
    // Конец без контура — обычный срез.
    own.path(&[1])?.messages(1).next()?;
    let name = own.text(5).unwrap_or_default().to_lowercase();
    let is = |word: &str| name.contains(word);
    let kind = if is("circle") {
        ArrowKind::Oval
    } else if is("diamond") || is("square") {
        ArrowKind::Diamond
    } else if is("open") {
        ArrowKind::Open
    } else if is("line") {
        ArrowKind::Stealth
    } else {
        ArrowKind::Triangle
    };
    Some(Arrow::new(kind))
}

pub fn shadow(own: Message, opacity: f64) -> Option<Shadow> {
    if own.flag(6) == Some(false) {
        return None;
    }
    let ink = own.message(1).and_then(Ink::read)?;
    let alpha = own.float(5).unwrap_or(1.0).clamp(0.0, 1.0) * opacity;
    let angle = own.float(2).unwrap_or(315.0);
    let visible = Ink {
        alpha: ink.alpha * alpha,
        ..ink
    };
    (!visible.is_clear()).then(|| Shadow {
        color: visible.color(1.0),
        blur: emu(own.int(4).unwrap_or(0).clamp(0, 500) as f64),
        distance: emu(own.float(3).unwrap_or(0.0).clamp(0.0, 1000.0)),
        angle: ((-angle).rem_euclid(360.0) * 60_000.0).round() as i32,
        scale: (100_000, 100_000),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(parts: &[(u8, f32)], model: u8) -> Vec<u8> {
        let mut output = vec![0x08, model];
        for (field, value) in parts {
            output.push(field << 3 | 5);
            output.extend(value.to_le_bytes());
        }
        output
    }

    #[test]
    fn every_color_model_becomes_rgb() {
        let red = color(&[(3, 1.0), (4, 0.0), (5, 0.0), (6, 0.5)], 1);
        let red = Ink::read(Message::new(&red)).unwrap();
        assert_eq!((red.color, red.alpha), ([255, 0, 0], 0.5));
        assert_eq!(red.flat(), [255, 128, 128]);
        let grey = color(&[(11, 0.0)], 3);
        assert_eq!(Ink::read(Message::new(&grey)).unwrap().color, [0; 3]);
        let cyan = color(&[(7, 1.0), (10, 0.0)], 2);
        let cyan = Ink::read(Message::new(&cyan)).unwrap();
        assert_eq!(cyan.color, [0, 255, 255]);
    }
}
