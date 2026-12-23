//! Эффекты вокруг фигуры: тень, свечение, отражение и мягкие края.

use crate::{Color, ColorChange};

/// EMU в пункте.
const POINT: i64 = 12_700;

/// Внешняя тень. Размеры в EMU, угол в шестидесятитысячных долях градуса.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Shadow {
    pub color: Color,
    pub blur: i64,
    pub distance: i64,
    pub angle: i32,
    /// Размер тени относительно фигуры, в стотысячных долях.
    pub scale: (i32, i32),
}

impl Shadow {
    /// Мягкая тень вниз и вправо, как в галерее PowerPoint.
    pub fn soft() -> Self {
        Self {
            color: Color::rgb([0, 0, 0]).with(ColorChange::Alpha, 40_000),
            blur: 50_800,
            distance: 38_100,
            angle: 2_700_000,
            scale: (100_000, 100_000),
        }
    }
}

/// Свечение вокруг контура.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Glow {
    pub color: Color,
    /// Ширина в EMU.
    pub radius: i64,
}

impl Glow {
    pub const RADIUS: i64 = 8 * POINT;

    pub fn new(color: Color) -> Self {
        Self {
            color: color.with(ColorChange::Alpha, 40_000),
            radius: Self::RADIUS,
        }
    }
}

/// Отражение под фигурой. Доли — стотысячные.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Reflection {
    pub blur: i64,
    pub distance: i64,
    /// Непрозрачность у фигуры и на дальнем краю.
    pub alpha: (i32, i32),
    /// Между какими долями высоты она меняется.
    pub stops: (i32, i32),
}

impl Reflection {
    /// Отражение до половины высоты, как в галерее PowerPoint.
    pub fn half() -> Self {
        Self {
            blur: 6350,
            distance: 0,
            alpha: (50_000, 300),
            stops: (0, 55_000),
        }
    }

    /// Непрозрачность на доле `at` высоты от края у фигуры.
    pub fn opacity(&self, at: f64) -> f64 {
        let part = |value: i32| f64::from(value) / 100_000.0;
        let (start, end) = (part(self.stops.0), part(self.stops.1));
        let share = match end > start {
            true => ((at - start) / (end - start)).clamp(0.0, 1.0),
            false => f64::from(u8::from(at >= end)),
        };
        let (near, far) = (part(self.alpha.0), part(self.alpha.1));
        (near + (far - near) * share).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct Effects {
    pub shadow: Option<Shadow>,
    pub glow: Option<Glow>,
    pub reflection: Option<Reflection>,
    /// Ширина мягкого края в EMU. Ноль — край резкий.
    pub soft_edge: i64,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}
