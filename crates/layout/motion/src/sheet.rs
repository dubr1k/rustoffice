//! Часть слайда в пространстве и её проекция на экран.

use crate::mask::Area;

/// Расстояние от зрителя до плоскости экрана в ширинах слайда.
const EYE: f64 = 1.5;

/// Ось поворота, лежащая в плоскости экрана.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// Размеры поперёк экрана — в долях ширины и высоты слайда, глубина — в долях
/// стороны, вдоль которой идёт поворот. Глубина растёт к зрителю.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub area: Area,
    pub axis: Axis,
    /// Угол в градусах. Положительный ведёт ближнюю точку вправо или вниз.
    pub angle: f64,
    /// Место оси: от середины слайда вдоль поворота и в глубину.
    pub pivot: (f64, f64),
    pub shift: (f64, f64, f64),
}

impl Sheet {
    pub fn flat(shift: (f64, f64, f64)) -> Self {
        Self {
            area: Area::WHOLE,
            axis: Axis::Vertical,
            angle: 0.0,
            pivot: (0.0, 0.0),
            shift,
        }
    }

    /// Место точки слайда на экране в долях слайда. `aspect` — отношение
    /// ширины слайда к высоте.
    pub fn place(&self, (x, y): (f64, f64), aspect: f64) -> (f64, f64) {
        let mut at = [(x - 0.5) * aspect, y - 0.5];
        let (along, side) = match self.axis {
            Axis::Vertical => (0, aspect),
            Axis::Horizontal => (1, 1.0),
        };
        let (middle, back) = (self.pivot.0 * side, self.pivot.1 * side);
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let from = at[along] - middle;
        at[along] = middle + cos * from - sin * back;
        let depth = back - sin * from - cos * back + self.shift.2 * side;
        let eye = EYE * aspect;
        // Точка за спиной зрителя не должна вывернуть проекцию.
        let grown = eye / (eye - depth).max(eye * 0.02);
        (
            0.5 + (at[0] / aspect + self.shift.0) * grown,
            0.5 + (at[1] + self.shift.1) * grown,
        )
    }

    /// Лицевая сторона обращена к зрителю.
    pub fn is_facing(&self, aspect: f64) -> bool {
        let area = &self.area;
        let corners = [
            (area.left, area.top),
            (area.right, area.top),
            (area.left, area.bottom),
        ];
        let [a, b, c] = corners.map(|corner| self.place(corner, aspect));
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 0.0
    }

    /// Яркость: отвёрнутая грань темнее.
    pub fn light(&self) -> f64 {
        0.45 + 0.55 * self.angle.to_radians().cos().abs()
    }
}
