//! Вид фигуры свойствами двоичного рисунка.

use ro_codecs::bytes::Put;
use ro_figures::{Anchor, Body, Figure, Flow, TURN};
use ro_shapes::{
    Arrow, ArrowKind, Color, Crop, Dash, Fill, Gradient, GradientKind, Line, Look, Rgba, Shadow,
};

use super::{Table, contour, preset, put};
use crate::shape::HEAD;
use crate::{Bounds, id};

/// Номера рамки рисунка и надписи.
const PICTURE_FRAME: u16 = 75;
const TEXT_BOX: u16 = 202;
/// Этой рамкой обозначен объект документа: диаграмма.
const HOST: u16 = 201;
/// Трапеция в двоичном формате стоит широкой стороной вверх.
const TRAPEZOID: u16 = 8;

const HAS_PLACE: u32 = 0x200;
const HAS_KIND: u32 = 0x800;

/// Что о цветах и картинках знает документ, в который пишут.
pub trait Ink {
    fn color(&self, color: &Color) -> Rgba;

    /// Номер картинки в хранилище.
    fn picture(&mut self, resource: &str) -> Option<u32>;
}

/// Фигура, готовая к записи: вид, признаки и свойства.
#[derive(Debug, Clone, Default)]
pub struct Drawn {
    pub kind: u16,
    pub flags: u32,
    pub table: Table,
    /// Часть вида записана приближённо.
    pub is_rough: bool,
}

/// Фигура общей модели. `size` — ширина и высота до поворота.
pub fn figure(own: &Figure, size: (f64, f64), ink: &mut dyn Ink) -> Drawn {
    let mut output = Drawn {
        flags: HAS_KIND | HAS_PLACE,
        ..Drawn::default()
    };
    let is_box = own.is_text_box && own.geometry.is_rectangle();
    let known = preset::kind(&own.geometry, size, &mut output.table);
    output.kind = match known {
        Some(_) if is_box => TEXT_BOX,
        Some(kind) => kind,
        None => {
            contour::put(&own.geometry, size, &mut output.table);
            0
        }
    };
    let is_line = own.is_line || own.geometry.is_open();
    if is_line && matches!(output.kind, 32..=40) {
        output.flags |= 0x100;
    }
    let flips = (own.flips.0, own.flips.1 != (output.kind == TRAPEZOID));
    output.place(own.rotation, flips);
    output.look(&own.look, is_line, ink);
    if let Some(body) = &own.body {
        output.body(body);
    }
    output
}

impl Drawn {
    /// Рамка рисунка.
    pub fn picture(number: u32, crop: Crop) -> Self {
        let mut output = Self {
            kind: PICTURE_FRAME,
            flags: HAS_KIND | HAS_PLACE,
            ..Self::default()
        };
        output.table.set(id::PICTURE, number);
        let sides = [
            (id::CROP_TOP, crop.top),
            (id::CROP_BOTTOM, crop.bottom),
            (id::CROP_LEFT, crop.left),
            (id::CROP_RIGHT, crop.right),
        ];
        for (id, share) in sides {
            if share != 0 {
                output.table.fraction(id, f64::from(share) / 100_000.0);
            }
        }
        output.table.flag(id::LINE_FLAGS, 3, false);
        output
    }

    /// Рамка без вида: её занимает объект документа.
    pub fn host() -> Self {
        Self {
            kind: HOST,
            flags: HAS_KIND | HAS_PLACE,
            ..Self::default()
        }
    }

    /// Поворот в единицах модели и отражение.
    pub fn place(&mut self, rotation: i64, flips: (bool, bool)) {
        let turn = rotation.rem_euclid(TURN);
        if turn != 0 {
            let degrees = turn as f64 / TURN as f64 * 360.0;
            self.table.fraction(id::ROTATION, degrees);
        }
        self.flags |= u32::from(flips.0) << 6 | u32::from(flips.1) << 7;
    }

    pub fn name(&mut self, name: &str, description: &str) {
        self.table.text(id::NAME, name);
        self.table.text(id::DESCRIPTION, description);
    }

    /// Номер, признаки и свойства фигуры.
    pub fn put(&self, id: u32, flags: u32, output: &mut Vec<u8>) {
        let mut head = Vec::new();
        head.put_u32(id);
        head.put_u32(self.flags | flags);
        put(output, (2, self.kind, HEAD), &head);
        if !self.table.is_empty() {
            self.table.put(output);
        }
    }

    pub fn look(&mut self, look: &Look, is_line: bool, ink: &mut dyn Ink) {
        if is_line {
            self.table.flag(id::FILL_FLAGS, 4, false);
        } else {
            self.fill(&look.fill, ink);
        }
        self.line(&look.line, ink);
        if let Some(shadow) = &look.effects.shadow {
            self.shadow(shadow, ink);
        }
        let mut rest = look.effects.clone();
        rest.shadow = None;
        self.is_rough |= !rest.is_empty() || look.solid.is_some();
    }

    fn paint(&mut self, (color, opacity): (u16, u16), own: &Color, ink: &dyn Ink) {
        let [red, green, blue, alpha] = ink.color(own);
        self.table
            .set(color, u32::from_le_bytes([red, green, blue, 0]));
        if alpha < 255 {
            self.table.fraction(opacity, f64::from(alpha) / 255.0);
        }
    }

    pub fn fill(&mut self, fill: &Fill, ink: &mut dyn Ink) {
        const FRONT: (u16, u16) = (id::FILL_COLOR, id::FILL_OPACITY);
        let is_filled = match fill {
            Fill::None => false,
            Fill::Solid(color) => {
                self.paint(FRONT, color, ink);
                true
            }
            Fill::Gradient(gradient) => {
                self.gradient(gradient, ink);
                true
            }
            Fill::Picture {
                resource,
                is_tiled,
                tone,
                crop,
            } => match ink.picture(resource) {
                Some(number) => {
                    self.table.set(id::FILL_KIND, if *is_tiled { 2 } else { 3 });
                    self.table.set(id::FILL_PICTURE, number);
                    if tone.opacity < 100_000 {
                        let share = f64::from(tone.opacity) / 100_000.0;
                        self.table.fraction(id::FILL_OPACITY, share);
                    }
                    self.is_rough |= tone.duotone.is_some()
                        || tone.correction != Default::default()
                        || !crop.is_empty();
                    true
                }
                None => {
                    self.is_rough = true;
                    false
                }
            },
            // Узор хранился бы картинкой, вместо него берётся средний цвет.
            Fill::Pattern { front, back, .. } => {
                let (front, back) = (ink.color(front), ink.color(back));
                let mix = |at: usize| u8::midpoint(front[at], back[at]);
                self.paint(FRONT, &Color::rgb([mix(0), mix(1), mix(2)]), ink);
                self.is_rough = true;
                true
            }
        };
        self.table.flag(id::FILL_FLAGS, 4, is_filled);
    }

    fn gradient(&mut self, own: &Gradient, ink: &dyn Ink) {
        const FRONT: (u16, u16) = (id::FILL_COLOR, id::FILL_OPACITY);
        const BACK: (u16, u16) = (id::FILL_BACK, id::FILL_BACK_OPACITY);
        // В OfficeArt первый цвет заливки стоит в конце перехода, у края фигуры.
        let stops = &own.stops;
        let kind = match own.kind {
            GradientKind::Linear { angle, scaled } => {
                let angle = f64::from(angle) / 60_000.0 - 90.0;
                self.table.fraction(id::FILL_ANGLE, angle);
                if scaled { 7 } else { 4 }
            }
            GradientKind::Circle { focus }
            | GradientKind::Rectangle { focus }
            | GradientKind::Shape { focus } => {
                let [left, top, right, bottom] = focus.map(|own| f64::from(own) / 100_000.0);
                let edges = [left, top, 1.0 - right, 1.0 - bottom];
                for (share, at) in edges.into_iter().zip(id::FILL_TO..) {
                    self.table.fraction(at, share);
                }
                self.is_rough |= matches!(own.kind, GradientKind::Circle { .. });
                if matches!(own.kind, GradientKind::Shape { .. }) {
                    6
                } else {
                    5
                }
            }
        };
        self.table.set(id::FILL_KIND, kind);
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return;
        };
        self.paint(FRONT, &last.color, ink);
        self.paint(BACK, &first.color, ink);
        self.table.set(id::FILL_FOCUS, 0);
        // Переход туда и обратно PowerPoint хранит двумя цветами и серединой:
        // список цветов понимают не все программы.
        if let [first, middle, last] = stops.as_slice()
            && matches!(own.kind, GradientKind::Linear { .. })
            && (first.at, middle.at, last.at) == (0, 50_000, 100_000)
            && ink.color(&first.color) == ink.color(&last.color)
        {
            self.paint(BACK, &middle.color, ink);
            self.table.set(id::FILL_FOCUS, 50);
            return;
        }
        if stops.len() > 2 || first.at != 0 || last.at != 100_000 {
            let items = stops.iter().rev().map(|stop| {
                let [red, green, blue, _] = ink.color(&stop.color);
                let mut item = vec![red, green, blue, 0];
                let at = 100_000_u32.saturating_sub(stop.at);
                item.put_u32((f64::from(at) / 100_000.0 * 65_536.0).round() as u32);
                item
            });
            let items: Vec<Vec<u8>> = items.collect();
            self.table.array(id::FILL_STOPS, 8, &items);
        }
    }

    pub fn line(&mut self, line: &Line, ink: &dyn Ink) {
        let color = line.fill.color();
        self.table.flag(id::LINE_FLAGS, 3, color.is_some());
        let Some(color) = color else {
            return;
        };
        self.is_rough |= !matches!(line.fill, Fill::Solid(_));
        self.paint((id::LINE_COLOR, id::LINE_OPACITY), color, ink);
        self.table.signed(id::LINE_WIDTH, line.width);
        let dash = match line.dash {
            Dash::Solid => 0,
            Dash::SystemDash => 1,
            Dash::SystemDot => 2,
            Dash::SystemDashDot => 3,
            Dash::SystemDashDotDot => 4,
            Dash::Dot => 5,
            Dash::Dash => 6,
            Dash::LongDash => 7,
            Dash::DashDot => 8,
            Dash::LongDashDot => 9,
            Dash::LongDashDotDot => 10,
        };
        if dash != 0 {
            self.table.set(id::LINE_DASH, dash);
        }
        let head = (id::LINE_HEAD, id::LINE_HEAD_WIDTH, id::LINE_HEAD_LENGTH);
        let tail = (id::LINE_TAIL, id::LINE_TAIL_WIDTH, id::LINE_TAIL_LENGTH);
        self.arrow(line.head, head);
        self.arrow(line.tail, tail);
    }

    fn arrow(&mut self, arrow: Option<Arrow>, (kind, width, length): (u16, u16, u16)) {
        let Some(arrow) = arrow else {
            return;
        };
        let number = match arrow.kind {
            ArrowKind::Triangle => 1,
            ArrowKind::Stealth => 2,
            ArrowKind::Diamond => 3,
            ArrowKind::Oval => 4,
            ArrowKind::Open => 5,
        };
        self.table.set(kind, number);
        self.table.set(width, u32::from(arrow.width.min(2)));
        self.table.set(length, u32::from(arrow.length.min(2)));
    }

    fn shadow(&mut self, shadow: &Shadow, ink: &dyn Ink) {
        self.paint((id::SHADOW_COLOR, id::SHADOW_OPACITY), &shadow.color, ink);
        let angle = (f64::from(shadow.angle) / 60_000.0).to_radians();
        let distance = shadow.distance as f64;
        let side = |share: f64| (distance * share).round() as i64;
        self.table.signed(id::SHADOW_X, side(angle.cos()));
        self.table.signed(id::SHADOW_Y, side(angle.sin()));
        self.table.flag(id::SHADOW_FLAGS, 1, true);
        self.is_rough |= shadow.blur > 0 || shadow.scale != (100_000, 100_000);
    }

    /// Поля, направление и место текста.
    pub fn body(&mut self, body: &Body) {
        let sides = [id::TEXT_LEFT, id::TEXT_TOP, id::TEXT_RIGHT, id::TEXT_BOTTOM];
        for (id, inset) in sides.into_iter().zip(body.insets) {
            self.table.signed(id, inset);
        }
        self.table.set(id::WRAP, if body.wraps { 0 } else { 2 });
        self.table.set(
            id::ANCHOR,
            match body.anchor {
                Anchor::Top => 0,
                Anchor::Middle => 1,
                Anchor::Bottom => 2,
            },
        );
        self.table.set(
            id::FLOW,
            match body.flow {
                Flow::Horizontal => 0,
                Flow::Down => 1,
                Flow::Up => 2,
            },
        );
    }
}

/// Место фигуры в записи: у стоящей на боку записывается повёрнутая рамка.
pub fn turned(own: &Bounds, is_sideways: bool) -> Bounds {
    if !is_sideways {
        return *own;
    }
    let (width, height) = (own.width(), own.height());
    let (x, y) = (
        f64::from(own.left) + (width - height) / 2.0,
        f64::from(own.top) + (height - width) / 2.0,
    );
    Bounds {
        left: x.round() as i32,
        top: y.round() as i32,
        right: (x + height).round() as i32,
        bottom: (y + width).round() as i32,
    }
}
