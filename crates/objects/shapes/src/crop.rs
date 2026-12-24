//! Маркеры обрезки в координатах холста относительно центра рамки.
//! Поворот задан в единицах DrawingML. Отражение меняет сторону исходника.
use crate::Crop;

#[derive(Clone, Copy, Debug)]
pub struct CropFrame {
    pub size: [f64; 2],
    pub rotation: i64,
    pub flips: (bool, bool),
    pub crop: Crop,
}

#[derive(Clone, Copy, Debug)]
pub enum CropRule {
    KeepFrame,
    KeepScale,
}

impl Crop {
    pub fn sides(self) -> [i32; 4] {
        [self.left, self.top, self.right, self.bottom]
    }
}

impl CropFrame {
    fn rotate(self, [x, y]: [f64; 2], inverse: bool) -> [f64; 2] {
        let angle = (self.rotation.rem_euclid(21600000) as f64 / 60000.).to_radians();
        let (sin, cos) = if inverse { -angle } else { angle }.sin_cos();
        [x * cos - y * sin, y * cos + x * sin]
    }

    /// Положение маркера для предварительного просмотра. Угол или середина
    /// стороны задаются парой направлений из −1, 0, 1 до поворота.
    pub fn handle(self, grip: (i8, i8), preview: Crop) -> Option<[f64; 2]> {
        let known = self.crop.sides();
        let next = preview.sides();
        let mut point = [0.; 2];
        for (axis, (dir, flip)) in [(grip.0, self.flips.0), (grip.1, self.flips.1)]
            .into_iter()
            .enumerate()
        {
            let size = self.size[axis];
            let visible = 100000. - f64::from(known[axis]) - f64::from(known[axis + 2]);
            if !size.is_finite() || size <= 0. || visible <= 0. {
                return None;
            }
            let edge = |i: usize| (f64::from(next[i]) - f64::from(known[i])) / visible;
            let (left, right) = if flip {
                (axis + 2, axis)
            } else {
                (axis, axis + 2)
            };
            let (a, b) = (edge(left) - 0.5, 0.5 - edge(right));
            point[axis] = size
                * match dir {
                    -1 => a,
                    1 => b,
                    0 => (a + b) / 2.,
                    _ => return None,
                };
        }
        Some(self.rotate(point, false))
    }

    /// Смещение от начала жеста, в единицах размера на экране.
    pub fn drag(self, grip: (i8, i8), delta: [f64; 2], rule: CropRule) -> Option<Crop> {
        if !delta.into_iter().all(f64::is_finite) || grip == (0, 0) {
            return None;
        }
        self.handle(grip, self.crop)?;
        let local = self.rotate(delta, true);
        let mut sides = self.crop.sides();
        let (min, least) = match rule {
            CropRule::KeepFrame => (0, 1),
            CropRule::KeepScale => (-100000, 5000),
        };
        for (axis, (dir, flip)) in [(grip.0, self.flips.0), (grip.1, self.flips.1)]
            .into_iter()
            .enumerate()
        {
            if dir == 0 {
                continue;
            }
            let at = if (dir > 0) ^ flip { axis + 2 } else { axis };
            let other = sides[(at + 2) % 4];
            let limit = (100000_i32 - least)
                .saturating_sub(other)
                .min(100000 - least);
            if limit < min {
                return None;
            }
            let visible = 100000. - f64::from(sides[at]) - f64::from(other);
            let change = -f64::from(dir) * local[axis] / self.size[axis] * visible;
            sides[at] = ((f64::from(sides[at]) + change).round() as i32).clamp(min, limit);
        }
        sides
            .into_iter()
            .all(|v| (min..=100000 - least).contains(&v))
            .then(|| sides.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FRAME: CropFrame = CropFrame {
        size: [200., 100.],
        rotation: 5400000,
        flips: (true, false),
        crop: Crop {
            left: 10000,
            right: 10000,
            top: 0,
            bottom: 0,
        },
    };
    #[test]
    fn rotated_mirror_moves_source_right_and_top() {
        let next = FRAME
            .drag((-1, -1), [-10., 50.], CropRule::KeepFrame)
            .unwrap();
        assert_eq!(next.sides(), [10000, 10000, 30000, 0]);
        let [x, y] = FRAME.handle((-1, -1), next).unwrap();
        assert!((x - 40.).abs() < 1e-8 && (y + 50.).abs() < 1e-8);
    }
    #[test]
    fn diagonal_edge_projects_motion_and_clamps_to_editor_limits() {
        let frame = CropFrame {
            rotation: 2700000,
            ..FRAME
        };
        for (rule, max) in [(CropRule::KeepScale, 85000), (CropRule::KeepFrame, 89999)] {
            let at = |delta| frame.drag((1, 0), delta, rule).unwrap().left;
            assert_eq!(at([30., -30.]), 10000);
            assert_eq!(at([-500., -500.]), max);
        }
        assert!(
            frame
                .drag((1, 1), [f64::NAN, 0.], CropRule::KeepFrame)
                .is_none()
        );
    }
}
