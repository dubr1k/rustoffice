//! Фигура с глубиной и поворотом камеры.

use egui::layers::ShapeIdx;
use egui::{Pos2, Rect, pos2, vec2};
use ro_scene::Placed;
use ro_slides::shapes::{Color, ColorChange, Effects, Fill, Look, Theme, View};
use ro_slides::{EMU_PER_POINT, Presentation, Shape, Slide};
use ro_view_kit::{Drawn, Placing};

use crate::paint::Artist;
use crate::pose::Pose;
use crate::turn::Turn;

/// Больше слоёв боковой грани на глаз не различить.
const MOST_LAYERS: f32 = 64.0;
/// Точек экрана между слоями боковой грани.
const STEP: f32 = 0.75;

/// Рамка, которая ничего не срезает.
const EVERYWHERE: Rect = Rect {
    min: pos2(-1.0e6, -1.0e6),
    max: pos2(1.0e6, 1.0e6),
};

fn points(emu: i64) -> f32 {
    (emu as f64 / EMU_PER_POINT as f64) as f32
}

/// Проекция фигуры. `None` — она плоская или камера смотрит прямо.
pub(crate) fn view(shape: &Shape) -> Option<View> {
    View::of(shape.look.solid.as_ref()?)
}

/// Место фигуры на экране: рамка без поворота и поворот поверх камеры.
#[derive(Clone, Copy)]
pub(crate) struct Stand {
    pub view: View,
    pub rect: Rect,
    pub turn: Turn,
}

impl Stand {
    /// Точка плоского рисунка на глубине `depth` пунктов за лицевой гранью.
    fn place(&self, at: Pos2, depth: f32, scale: f32) -> Pos2 {
        let from = (at - self.rect.center()) / scale;
        let (x, y) = self
            .view
            .place((f64::from(from.x), f64::from(from.y), f64::from(-depth)));
        let flat = self.rect.center() + vec2(x as f32, y as f32) * scale;
        self.turn.apply(flat)
    }
}

impl Artist<'_, '_> {
    /// Рисует фигуру плоской, снимает рисунок и ставит его в проекцию.
    pub(crate) fn solid(
        &mut self,
        show: &Presentation,
        slide: &Slide,
        theme: &Theme,
        placed: &Placed<'_>,
        stand: &Stand,
        pose: &Pose,
    ) {
        // Рамка окна срезала бы рисунок до проекции, поэтому она вернётся позже.
        let clip = self.painter.clip_rect();
        if stand.view.is_facing() {
            self.sides(theme, placed, stand, pose.opacity, clip);
        }
        let start = self.mark();
        self.painter.set_clip_rect(EVERYWHERE);
        let flat = Turn::new(stand.rect.center(), 0.0);
        self.content(show, slide, theme, placed, (stand.rect, flat), pose);
        let face = self.taken(start);
        self.painter.set_clip_rect(clip);
        let solid = placed.shape.look.solid.as_ref();
        let lift = solid.map_or(0.0, |solid| points(solid.lift));
        let map = |at| stand.place(at, -lift, self.scale);
        face.paint(
            &self.painter,
            &Placing {
                map: &map,
                is_parallel: stand.view.is_parallel(),
                light: 1.0,
            },
        );
        if !stand.view.is_facing() {
            self.sides(theme, placed, stand, pose.opacity, clip);
        }
    }

    /// Боковые грани: силуэт фигуры, повторённый вглубь.
    fn sides(
        &mut self,
        theme: &Theme,
        placed: &Placed<'_>,
        stand: &Stand,
        opacity: f32,
        clip: Rect,
    ) {
        let look = &placed.shape.look;
        let Some(solid) = look.solid.as_ref().filter(|solid| solid.depth > 0) else {
            return;
        };
        let (depth, lift) = (points(solid.depth), points(solid.lift));
        let start = self.mark();
        self.painter.set_clip_rect(EVERYWHERE);
        let color = solid.depth_color.clone().unwrap_or_else(|| own_color(look));
        let mut line = look.line.clone();
        if !line.is_none() {
            line.fill = Fill::Solid(color.clone());
        }
        let look = Look {
            fill: match look.fill.is_none() && placed.shape.resource.is_none() {
                true => Fill::None,
                false => Fill::Solid(color),
            },
            line,
            effects: Effects::default(),
            solid: None,
        };
        self.figure(
            &placed.shape.geometry,
            &look,
            theme,
            stand.rect,
            Turn::new(stand.rect.center(), 0.0),
            placed.flips,
            opacity,
        );
        let drawn = self.taken(start);
        self.painter.set_clip_rect(clip);
        // Длина грани на экране решает, сколько слоёв её заполнят.
        let far = stand.place(stand.rect.center(), depth, self.scale);
        let near = stand.place(stand.rect.center(), 0.0, self.scale);
        let count = ((far - near).length() / STEP)
            .ceil()
            .clamp(1.0, MOST_LAYERS) as u16;
        let layers = 0..=count;
        let layers: Vec<u16> = match stand.view.is_facing() {
            true => layers.rev().collect(),
            false => layers.collect(),
        };
        for layer in layers {
            let own = depth * f32::from(layer) / f32::from(count);
            let map = |at| stand.place(at, own - lift, self.scale);
            drawn.paint(
                &self.painter,
                &Placing {
                    map: &map,
                    is_parallel: stand.view.is_parallel(),
                    light: 0.85,
                },
            );
        }
    }

    /// Снимает нарисованное после `start`.
    pub(crate) fn taken(&self, start: ShapeIdx) -> Drawn {
        Drawn::take(self.ctx, self.painter.layer_id(), start, EVERYWHERE)
    }
}

/// Цвет боковых граней без собственного: заливка фигуры темнее.
fn own_color(look: &Look) -> Color {
    let known = look.fill.color().or_else(|| look.line.fill.color());
    let known = known.cloned().unwrap_or_else(|| Color::rgb([0x80; 3]));
    known.with(ColorChange::Shade, 60_000)
}
