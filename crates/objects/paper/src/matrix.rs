//! Поворот, наклон, масштаб и сдвиг.

/// `x' = a·x + c·y + e`, `y' = b·x + d·y + f`, числа по порядку от `a` до `f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f32; 6]);

impl Matrix {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn shift(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// Поворот по часовой стрелке в радианах вокруг начала.
    pub fn turn(angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self([cos, sin, -sin, cos, 0.0, 0.0])
    }

    /// Сначала `first`, затем это преобразование.
    pub fn after(self, first: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = first.0;
        Self([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }

    pub fn apply(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }

    pub fn is_finite(self) -> bool {
        self.0.iter().all(|value| value.is_finite())
    }

    /// Преобразование, которое переводит одну тройку точек в другую. `None` —
    /// исходные точки лежат на одной прямой.
    pub fn between(from: [[f32; 2]; 3], to: [[f32; 2]; 3]) -> Option<Self> {
        let side = |points: [[f32; 2]; 3], index: usize| {
            [
                points[index][0] - points[0][0],
                points[index][1] - points[0][1],
            ]
        };
        let ([ux, uy], [vx, vy]) = (side(from, 1), side(from, 2));
        let area = ux * vy - vx * uy;
        if area.abs() < 1e-12 {
            return None;
        }
        let ([px, py], [qx, qy]) = (side(to, 1), side(to, 2));
        let a = (px * vy - qx * uy) / area;
        let c = (qx * ux - px * vx) / area;
        let b = (py * vy - qy * uy) / area;
        let d = (qy * ux - py * vx) / area;
        let [x, y] = from[0];
        let matrix = Self([
            a,
            b,
            c,
            d,
            to[0][0] - a * x - c * y,
            to[0][1] - b * x - d * y,
        ]);
        matrix.is_finite().then_some(matrix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(one: [f32; 2], other: [f32; 2]) -> bool {
        (one[0] - other[0]).abs() < 1e-3 && (one[1] - other[1]).abs() < 1e-3
    }

    #[test]
    fn turns_clockwise_then_moves() {
        let matrix = Matrix::shift(10.0, 20.0).after(Matrix::turn(std::f32::consts::FRAC_PI_2));
        assert!(is_near(matrix.apply([1.0, 0.0]), [10.0, 21.0]));
        assert!(is_near(matrix.apply([0.0, 1.0]), [9.0, 20.0]));
    }

    #[test]
    fn found_by_three_points() {
        let wanted = Matrix([2.0, 0.5, -1.0, 3.0, 7.0, -4.0]);
        let from = [[0.1, 0.2], [0.9, 0.2], [0.1, 0.7]];
        let found = Matrix::between(from, from.map(|point| wanted.apply(point))).unwrap();
        assert!(is_near(found.apply([0.5, 0.5]), wanted.apply([0.5, 0.5])));
        assert!(Matrix::between([[0.0; 2]; 3], from).is_none());
    }
}
