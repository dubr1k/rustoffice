//! Правка одного эффекта. Остальные свойства вида остаются.

use crate::{Bevel, Camera, Color, Glow, Look, Reflection, Shadow, Slot, Solid};

/// Размеры в EMU. Ноль убирает эффект.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookChange {
    Shadow(bool),
    /// Цвет свечения. `None` убирает его.
    Glow(Option<Color>),
    GlowSize(i64),
    Reflection(bool),
    SoftEdge(i64),
    Bevel(i64),
    Depth(i64),
    /// Имя вида камеры. Собственный поворот при этом сбрасывается.
    Camera(String),
}

impl Look {
    pub fn change(&mut self, change: &LookChange) {
        let effects = &mut self.effects;
        match change {
            LookChange::Shadow(on) => effects.shadow = on.then(Shadow::soft),
            LookChange::Glow(color) => {
                let size = effects.glow.as_ref().map(|glow| glow.radius);
                effects.glow = color.clone().map(|color| {
                    let glow = Glow::new(color);
                    Glow {
                        radius: size.unwrap_or(glow.radius),
                        ..glow
                    }
                });
            }
            LookChange::GlowSize(0) => effects.glow = None,
            LookChange::GlowSize(size) => {
                let glow = &mut effects.glow;
                let glow = glow.get_or_insert_with(|| Glow::new(Color::theme(Slot::Accent1)));
                glow.radius = *size;
            }
            LookChange::Reflection(on) => effects.reflection = on.then(Reflection::half),
            LookChange::SoftEdge(size) => effects.soft_edge = *size,
            LookChange::Bevel(size) => self.reshape(|solid| {
                solid.top = match (&mut solid.top, *size) {
                    (_, 0) => None,
                    (Some(known), size) => Some(Bevel {
                        preset: std::mem::take(&mut known.preset),
                        width: size,
                        height: size,
                    }),
                    (None, size) => Some(Bevel::round(size)),
                };
            }),
            LookChange::Depth(depth) => self.reshape(|solid| solid.depth = *depth),
            LookChange::Camera(name) => self.reshape(|solid| solid.camera = Camera::new(name)),
        }
    }

    /// Плоская фигура описания объёма не хранит.
    fn reshape(&mut self, change: impl FnOnce(&mut Solid)) {
        let mut solid = self.solid.take().unwrap_or_default();
        change(&mut solid);
        self.solid = (!solid.is_flat()).then_some(solid);
    }
}
