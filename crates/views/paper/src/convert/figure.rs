//! Линии, прямоугольники, овалы и кривые.

use egui::epaint::{
    CircleShape, ColorMode, CubicBezierShape, EllipseShape, PathShape, PathStroke,
    QuadraticBezierShape, RectShape,
};
use egui::{Color32, Pos2, Rect, StrokeKind, Vec2, vec2};
use ro_paper::{Contour, Drawing, Matrix, Step, Stroke};

use super::{Converter, color, point};

/// Управляющие точки четверти окружности в долях радиуса.
const ROUND: f32 = 0.552_284_8;

pub(super) fn stroke(own: egui::Stroke) -> Option<Stroke> {
    let is_shown = own.width > 0.0 && own.color.a() > 0;
    is_shown.then(|| Stroke {
        width: own.width,
        color: color(own.color),
    })
}

fn fill(own: Color32) -> Option<ro_paper::Color> {
    (own.a() > 0).then(|| color(own))
}

/// Обводка пути. Цвет, который меняется вдоль линии, берётся в её середине.
fn along(own: &PathStroke, bounds: Rect) -> Option<Stroke> {
    let color = match &own.color {
        ColorMode::Solid(color) => *color,
        ColorMode::UV(color) => color(bounds, bounds.center()),
    };
    stroke(egui::Stroke::new(own.width, color))
}

/// Прямоугольник со скруглёнными углами: левый верхний, правый верхний,
/// правый нижний, левый нижний.
fn rounded(rect: Rect, corners: [f32; 4]) -> Vec<Step> {
    let largest = rect.size().min_elem().max(0.0) / 2.0;
    let corners = corners.map(|radius| radius.clamp(0.0, largest));
    let places = [
        (rect.left_top(), vec2(0.0, 1.0), vec2(1.0, 0.0)),
        (rect.right_top(), vec2(-1.0, 0.0), vec2(0.0, 1.0)),
        (rect.right_bottom(), vec2(0.0, -1.0), vec2(-1.0, 0.0)),
        (rect.left_bottom(), vec2(1.0, 0.0), vec2(0.0, -1.0)),
    ];
    let mut steps = Vec::with_capacity(10);
    for ((corner, back, forth), radius) in places.into_iter().zip(corners) {
        let (start, end) = (corner + back * radius, corner + forth * radius);
        steps.push(match steps.is_empty() {
            true => Step::Move(point(start)),
            false => Step::Line(point(start)),
        });
        if radius > 0.0 {
            let bend = radius * (1.0 - ROUND);
            steps.push(Step::Curve([
                point(corner + back * bend),
                point(corner + forth * bend),
                point(end),
            ]));
        }
    }
    steps.push(Step::Close);
    steps
}

fn turned(steps: Vec<Step>, center: Pos2, angle: f32) -> Vec<Step> {
    if angle == 0.0 {
        return steps;
    }
    let place = Matrix::shift(center.x, center.y)
        .after(Matrix::turn(angle))
        .after(Matrix::shift(-center.x, -center.y));
    let turn = |step| match step {
        Step::Move(point) => Step::Move(place.apply(point)),
        Step::Line(point) => Step::Line(place.apply(point)),
        Step::Curve(points) => Step::Curve(points.map(|point| place.apply(point))),
        Step::Close => Step::Close,
    };
    steps.into_iter().map(turn).collect()
}

fn oval(center: Pos2, radius: Vec2) -> Vec<Step> {
    let at = |x: f32, y: f32| point(center + vec2(x * radius.x, y * radius.y));
    vec![
        Step::Move(at(1.0, 0.0)),
        Step::Curve([at(1.0, ROUND), at(ROUND, 1.0), at(0.0, 1.0)]),
        Step::Curve([at(-ROUND, 1.0), at(-1.0, ROUND), at(-1.0, 0.0)]),
        Step::Curve([at(-1.0, -ROUND), at(-ROUND, -1.0), at(0.0, -1.0)]),
        Step::Curve([at(ROUND, -1.0), at(1.0, -ROUND), at(1.0, 0.0)]),
        Step::Close,
    ]
}

impl Converter<'_> {
    pub(super) fn contour(
        &mut self,
        steps: Vec<Step>,
        fill: Option<ro_paper::Color>,
        stroke: Option<Stroke>,
    ) {
        if fill.is_some() || stroke.is_some() {
            self.push(Drawing::Contour(Contour {
                steps,
                fill,
                stroke,
            }));
        }
    }

    pub(super) fn segment(&mut self, points: [Pos2; 2], own: egui::Stroke) {
        let [start, end] = points.map(point);
        self.contour(vec![Step::Move(start), Step::Line(end)], None, stroke(own));
    }

    pub(super) fn rect(&mut self, own: &RectShape) {
        let radius = own.corner_radius;
        let corners = [radius.nw, radius.ne, radius.se, radius.sw].map(f32::from);
        let shape = |grow: f32| {
            let rect = own.rect.expand(grow);
            // Острый угол остаётся острым и у внешней обводки.
            let corners = corners.map(|radius| match radius > 0.0 {
                true => (radius + grow).max(0.0),
                false => 0.0,
            });
            turned(rounded(rect, corners), own.rect.center(), own.angle)
        };
        match own.brush.as_deref().filter(|brush| brush.uv != Rect::ZERO) {
            Some(brush) if own.fill.a() > 0 => {
                let place = Matrix::shift(own.rect.center().x, own.rect.center().y)
                    .after(Matrix::turn(own.angle))
                    .after(Matrix::shift(-own.rect.center().x, -own.rect.center().y));
                let corners = [
                    own.rect.left_top(),
                    own.rect.right_top(),
                    own.rect.left_bottom(),
                ];
                let from = [
                    brush.uv.left_top(),
                    brush.uv.right_top(),
                    brush.uv.left_bottom(),
                ];
                let to = corners.map(|corner| place.apply(point(corner)));
                let place = Matrix::between(from.map(point), to);
                self.picture(brush.fill_texture_id, own.fill, place, shape(0.0));
            }
            _ => self.contour(shape(0.0), fill(own.fill), None),
        }
        let half = own.stroke.width / 2.0;
        let grow = match own.stroke_kind {
            StrokeKind::Inside => -half,
            StrokeKind::Middle => 0.0,
            StrokeKind::Outside => half,
        };
        self.contour(shape(grow), None, stroke(own.stroke));
    }

    pub(super) fn circle(&mut self, own: &CircleShape) {
        let steps = oval(own.center, Vec2::splat(own.radius));
        self.contour(steps, fill(own.fill), stroke(own.stroke));
    }

    pub(super) fn ellipse(&mut self, own: &EllipseShape) {
        let steps = turned(oval(own.center, own.radius), own.center, own.angle);
        self.contour(steps, fill(own.fill), stroke(own.stroke));
    }

    pub(super) fn path(&mut self, own: &PathShape) {
        let mut points = own.points.iter().copied().map(point);
        let Some(first) = points.next() else { return };
        let mut steps = vec![Step::Move(first)];
        steps.extend(points.map(Step::Line));
        if own.closed {
            steps.push(Step::Close);
        }
        let bounds = Rect::from_points(&own.points);
        let filling = fill(own.fill).filter(|_| own.closed);
        self.contour(steps, filling, along(&own.stroke, bounds));
    }

    pub(super) fn cubic(&mut self, own: &CubicBezierShape) {
        let [start, first, second, end] = own.points;
        self.curve(
            [start, first, second, end],
            own.closed,
            own.fill,
            &own.stroke,
        );
    }

    pub(super) fn quadratic(&mut self, own: &QuadraticBezierShape) {
        let [start, middle, end] = own.points;
        // Та же кривая с двумя управляющими точками.
        let toward = |from: Pos2| from + (middle - from) * (2.0 / 3.0);
        let points = [start, toward(start), toward(end), end];
        self.curve(points, own.closed, own.fill, &own.stroke);
    }

    fn curve(&mut self, points: [Pos2; 4], closed: bool, filling: Color32, line: &PathStroke) {
        let bounds = Rect::from_points(&points);
        let [start, first, second, end] = points.map(point);
        let mut steps = vec![Step::Move(start), Step::Curve([first, second, end])];
        if closed {
            steps.push(Step::Close);
        }
        let filling = fill(filling).filter(|_| closed);
        self.contour(steps, filling, along(line, bounds));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn sharp_corners_have_no_curves() {
        let rect = Rect::from_min_size(pos2(1.0, 2.0), vec2(10.0, 5.0));
        let steps = rounded(rect, [0.0; 4]);
        assert_eq!(steps[0], Step::Move([1.0, 2.0]));
        assert_eq!(steps.len(), 5);
        let round = rounded(rect, [100.0, 0.0, 0.0, 0.0]);
        // Радиус не больше половины меньшей стороны.
        assert_eq!(round[0], Step::Move([1.0, 4.5]));
        assert_eq!(round.len(), 6);
    }
}
