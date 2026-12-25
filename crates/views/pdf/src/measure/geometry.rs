//! Точки в пунктах PDF. Для сумм и произведений сохраняем точность f64.

use ro_pdf::Point;

fn delta(a: Point, b: Point) -> (f64, f64) {
    (
        f64::from(b.x) - f64::from(a.x),
        f64::from(b.y) - f64::from(a.y),
    )
}

pub(super) fn distance(a: Point, b: Point) -> f64 {
    let (x, y) = delta(a, b);
    x.hypot(y)
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    let (x, y) = delta(a, b);
    let (u, v) = delta(a, c);
    x * v - y * u
}

fn intersects(a: Point, b: Point, c: Point, d: Point) -> bool {
    let overlap = |a: f32, b: f32, c: f32, d: f32| a.min(b) <= c.max(d) && c.min(d) <= a.max(b);
    overlap(a.x, b.x, c.x, d.x)
        && overlap(a.y, b.y, c.y, d.y)
        && cross(a, b, c) * cross(a, b, d) <= 0.0
        && cross(c, d, a) * cross(c, d, b) <= 0.0
}

/// Замыкаем последнюю сторону автоматически. У самопересекающегося
/// многоугольника формула вернула бы разность площадей его частей.
pub(super) fn polygon(points: &[Point]) -> Option<(f64, Option<f64>)> {
    let count = points.len();
    if count < 3 {
        return None;
    }
    let edges = || {
        points
            .iter()
            .copied()
            .zip(points.iter().copied().cycle().skip(1))
    };
    let perimeter = edges().map(|(a, b)| distance(a, b)).sum();
    let mut twice = 0.0;
    for (i, (a, b)) in edges().enumerate() {
        for (j, (c, d)) in edges().enumerate().skip(i + 2) {
            if !(i == 0 && j == count - 1) && intersects(a, b, c, d) {
                return Some((perimeter, None));
            }
        }
        twice += cross(points[0], a, b);
    }
    Some((perimeter, (twice != 0.0).then_some(twice.abs() * 0.5)))
}
