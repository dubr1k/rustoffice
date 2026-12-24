//! Привязка маркера размера. Неподвижная сторона остаётся на месте
//! и при повороте. У группы меняется только её внешняя рамка.
use super::{Alignments, Guide};
use crate::{Rect, resize};
use ro_slides::{EMU_PER_POINT, Frame};

type Pair = (f64, f64);

fn rotate((x, y): Pair, angle: f64) -> Pair {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, y * cos + x * sin)
}

impl Alignments<'_> {
    /// Смещение в локальных осях фигуры в EMU. Нулевой допуск отключает привязку.
    pub fn sized(
        &self,
        start: &Frame,
        handle: (i8, i8),
        delta: (i64, i64),
        keeps: bool,
    ) -> (Frame, Vec<Guide>) {
        let angle = (start.rotation.rem_euclid(21600000) as f64 / 60000.).to_radians();
        let (x, y) = (f64::from(handle.0), f64::from(handle.1));
        let initial = resize(start, handle, delta.0, delta.1, keeps);
        let unit = EMU_PER_POINT as f64;
        let emu = |points: f64| (points * unit).round() as i64;
        let original = Rect::of(start);
        let (cx, cy) = original.center();
        let offset = rotate((original.width * x / 2., original.height * y / 2.), angle);
        let fixed = (cx - offset.0, cy - offset.1);
        let frame = |width, height| {
            let span = rotate((x * width as f64 / unit, y * height as f64 / unit), angle);
            let center = (fixed.0 + span.0 / 2., fixed.1 + span.1 / 2.);
            Frame {
                x: emu(center.0 - width as f64 / unit / 2.),
                y: emu(center.1 - height as f64 / unit / 2.),
                width,
                height,
                ..*start
            }
        };
        let raw = frame(initial.width, initial.height);
        let free = (raw, Vec::new());
        if self.tolerance <= 0. || !self.tolerance.is_finite() {
            return free;
        }
        let local = (
            x * initial.width as f64 / unit,
            y * initial.height as f64 / unit,
        );
        let span = rotate(local, angle);
        let end = (fixed.0 + span.0, fixed.1 + span.1);
        let sx = self.nearest(&[end.0], false);
        let sy = self.nearest(&[end.1], true);
        let mut lines = Vec::new();
        let (dx, dy) = if x != 0. && y != 0. && !keeps {
            if let Some((_, line)) = sx {
                lines.push(Guide::Vertical(line));
            }
            if let Some((_, line)) = sy {
                lines.push(Guide::Horizontal(line));
            }
            rotate((sx.map_or(0., |p| p.0), sy.map_or(0., |p| p.0)), -angle)
        } else {
            // Маркер движется вдоль одной прямой. Из двух возможных
            // пересечений выбираем ближайшее по настоящей длине хода.
            let mut candidates = Vec::new();
            for (hit, axis, vertical) in [(sx, span.0, true), (sy, span.1, false)] {
                if let Some((distance, line)) = hit
                    && axis.abs() > 1e-8
                {
                    let factor = distance / axis;
                    if factor.abs() * span.0.hypot(span.1) <= self.tolerance + 1e-8 {
                        let guide = if vertical {
                            Guide::Vertical(line)
                        } else {
                            Guide::Horizontal(line)
                        };
                        candidates.push((factor, guide));
                    }
                }
            }
            let Some(&(factor, _)) = candidates
                .iter()
                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
            else {
                return free;
            };
            lines.extend(
                candidates
                    .into_iter()
                    .filter(|(k, _)| (k - factor).abs() < 1e-9)
                    .map(|p| p.1),
            );
            (local.0 * factor, local.1 * factor)
        };
        let width = initial.width.saturating_add(emu(x * dx));
        let height = initial.height.saturating_add(emu(y * dy));
        if lines.is_empty()
            || (x != 0. && width < EMU_PER_POINT)
            || (y != 0. && height < EMU_PER_POINT)
        {
            return free;
        }
        (frame(width, height), lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn size_aligns_to_custom_and_slide_without_moving_opposite_corner() {
        let u = EMU_PER_POINT;
        let frame = Frame::new(100 * u, 100 * u, 100 * u, 50 * u);
        let mut lines = Alignments {
            others: &[],
            slide: (600., 400.),
            tolerance: 7.,
            custom: &[Guide::Vertical(250.)],
        };
        let (resized, found) = lines.sized(&frame, (1, 1), (47 * u, 48 * u), false);
        assert_eq!(resized, Frame::new(100 * u, 100 * u, 150 * u, 100 * u));
        assert_eq!(found.len(), 2);
        let (ratio, _) = lines.sized(&frame, (1, 1), (47 * u, 20 * u), true);
        assert_eq!(ratio, Frame::new(100 * u, 100 * u, 150 * u, 75 * u));
        lines.tolerance = 0.;
        let (free, hints) = lines.sized(&frame, (1, 1), (47 * u, 48 * u), false);
        assert_eq!(free.width, 147 * u);
        assert!(hints.is_empty());
    }
    #[test]
    fn turned_side_tracks_neighbour() {
        let u = EMU_PER_POINT;
        let frame = Frame {
            rotation: 5400000,
            ..Frame::new(200 * u, 300 * u, 100 * u, 20 * u)
        };
        let other = Frame::new(400 * u, 380 * u, 20 * u, 20 * u);
        let lines = Alignments {
            others: &[Rect::of(&other)],
            slide: (960., 540.),
            tolerance: 7.,
            custom: &[],
        };
        let (new, found) = lines.sized(&frame, (1, 0), (17 * u, 0), false);
        assert_eq!(new.width, 120 * u);
        assert_eq!(new.y, 310 * u);
        assert_eq!(found, [Guide::Horizontal(380.)]);
    }
}
