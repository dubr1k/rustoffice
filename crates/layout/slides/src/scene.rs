use ro_slides::{EMU_PER_POINT, Frame, Shape};

/// Прямоугольник в пунктах от левого верхнего угла слайда.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn of(frame: &Frame) -> Self {
        let points = |emu: i64| emu as f64 / EMU_PER_POINT as f64;
        Self {
            x: points(frame.x),
            y: points(frame.y),
            width: points(frame.width),
            height: points(frame.height),
        }
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

/// Фигура с окончательным местом на слайде.
#[derive(Debug, Clone, Copy)]
pub struct Placed<'a> {
    pub shape: &'a Shape,
    pub rect: Rect,
    /// Поворот в градусах по часовой стрелке.
    pub rotation: f64,
    /// Отражение слева направо и сверху вниз.
    pub flips: (bool, bool),
    /// Во сколько раз группа изменила размер фигуры.
    pub scale: f64,
    /// Фигура верхнего уровня, которую выделяет щелчок.
    pub owner: &'a Shape,
}

/// Раскладывает фигуры и содержимое групп в порядке слоёв, снизу вверх.
pub fn place(shapes: &[Shape]) -> Vec<Placed<'_>> {
    let mut output = Vec::new();
    for shape in shapes {
        add(
            &mut output,
            shape,
            shape,
            (&Transform::default(), &Turned::default()),
            0,
        );
    }
    output
}

/// Группы глубже этого показывать незачем, а файл может быть враждебным.
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy)]
struct Transform {
    scale: (f64, f64),
    shift: (f64, f64),
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale: (1.0, 1.0),
            shift: (0.0, 0.0),
        }
    }
}

impl Transform {
    fn apply(&self, rect: Rect) -> Rect {
        Rect {
            x: rect.x * self.scale.0 + self.shift.0,
            y: rect.y * self.scale.1 + self.shift.1,
            width: rect.width * self.scale.0,
            height: rect.height * self.scale.1,
        }
    }
}

/// Поворот и отражение групп, внутри которых лежит фигура.
#[derive(Debug, Clone, Copy)]
struct Turned {
    /// Матрица `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
    matrix: [f64; 6],
    rotation: f64,
    flips: (bool, bool),
}

impl Default for Turned {
    fn default() -> Self {
        Self {
            matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            rotation: 0.0,
            flips: (false, false),
        }
    }
}

impl Turned {
    fn point(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.matrix;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Поворот внутри уже повёрнутых групп. Отражение меняет его направление.
    fn angle(&self, own: f64) -> f64 {
        let sign = if self.flips.0 == self.flips.1 {
            1.0
        } else {
            -1.0
        };
        self.rotation + own * sign
    }

    fn inside(&self, center: (f64, f64), rotation: f64, flips: (bool, bool)) -> Self {
        let (sin, cos) = rotation.to_radians().sin_cos();
        let side = |flip: bool| if flip { -1.0 } else { 1.0 };
        let (sx, sy) = (side(flips.0), side(flips.1));
        // Сначала отражение, затем поворот, и оба вокруг середины группы.
        let own = [cos * sx, sin * sx, -sin * sy, cos * sy];
        let shift = (
            center.0 - own[0] * center.0 - own[2] * center.1,
            center.1 - own[1] * center.0 - own[3] * center.1,
        );
        let [a, b, c, d, ..] = self.matrix;
        let (e, f) = self.point(shift);
        Self {
            matrix: [
                a * own[0] + c * own[1],
                b * own[0] + d * own[1],
                a * own[2] + c * own[3],
                b * own[2] + d * own[3],
                e,
                f,
            ],
            rotation: self.angle(rotation),
            flips: (self.flips.0 ^ flips.0, self.flips.1 ^ flips.1),
        }
    }
}

fn add<'a>(
    output: &mut Vec<Placed<'a>>,
    owner: &'a Shape,
    shape: &'a Shape,
    (transform, turned): (&Transform, &Turned),
    depth: usize,
) {
    let flat = transform.apply(Rect::of(&shape.frame));
    let rotation = shape.frame.rotation as f64 / 60_000.0;
    let center = turned.point(flat.center());
    output.push(Placed {
        shape,
        rect: Rect {
            x: center.0 - flat.width / 2.0,
            y: center.1 - flat.height / 2.0,
            ..flat
        },
        rotation: turned.angle(rotation),
        flips: (
            shape.frame.flips.0 ^ turned.flips.0,
            shape.frame.flips.1 ^ turned.flips.1,
        ),
        scale: transform.scale.1,
        owner,
    });
    let inside = shape.group.as_ref().or(shape.preview.as_ref());
    let Some(group) = inside.filter(|_| depth < MAX_DEPTH) else {
        return;
    };
    let space = Rect::of(&group.space);
    let ratio = |size: f64, inner: f64| if inner > 0.0 { size / inner } else { 1.0 };
    let scale = (
        ratio(flat.width, space.width),
        ratio(flat.height, space.height),
    );
    let inner = Transform {
        scale,
        shift: (flat.x - space.x * scale.0, flat.y - space.y * scale.1),
    };
    let turned = turned.inside(flat.center(), rotation, shape.frame.flips);
    for child in &group.shapes {
        add(output, owner, child, (&inner, &turned), depth + 1);
    }
}

/// Маркер изменения размера рядом с точкой. Первая часть — сторона по
/// горизонтали (−1, 0, 1), вторая — по вертикали.
pub fn handle_at(rect: &Rect, x: f64, y: f64, tolerance: f64) -> Option<(i8, i8)> {
    let (middle_x, middle_y) = rect.center();
    let near = |a: f64, b: f64| (a - b).abs() <= tolerance;
    let side = |value: f64, start: f64, middle: f64, end: f64| {
        let sides = [(start, -1), (end, 1), (middle, 0)];
        let found = sides.iter().find(|(place, _)| near(value, *place));
        found.map(|(_, side)| *side)
    };
    let horizontal = side(x, rect.x, middle_x, rect.x + rect.width)?;
    let vertical = side(y, rect.y, middle_y, rect.y + rect.height)?;
    (horizontal != 0 || vertical != 0).then_some((horizontal, vertical))
}

/// Новый размер после перемещения маркера. Фигура не выворачивается.
pub fn resize(frame: &Frame, handle: (i8, i8), dx: i64, dy: i64, keep_ratio: bool) -> Frame {
    const MIN: i64 = EMU_PER_POINT;
    let axis = |start: i64, size: i64, side: i8, delta: i64| match side {
        -1 => {
            let size_new = (size - delta).max(MIN);
            (start + size - size_new, size_new)
        }
        1 => (start, (size + delta).max(MIN)),
        _ => (start, size),
    };
    let (mut x, mut width) = axis(frame.x, frame.width, handle.0, dx);
    let (mut y, mut height) = axis(frame.y, frame.height, handle.1, dy);
    if keep_ratio && handle.0 != 0 && handle.1 != 0 && frame.width > 0 && frame.height > 0 {
        let ratio = ro_slides::shapes::corner_scale(
            (frame.width as f64, frame.height as f64),
            (
                dx as f64 * f64::from(handle.0),
                dy as f64 * f64::from(handle.1),
            ),
            MIN as f64,
        );
        width = ((frame.width as f64 * ratio).round() as i64).max(MIN);
        height = ((frame.height as f64 * ratio).round() as i64).max(MIN);
        x = if handle.0 < 0 {
            frame.x + frame.width - width
        } else {
            frame.x
        };
        y = if handle.1 < 0 {
            frame.y + frame.height - height
        } else {
            frame.y
        };
    }
    Frame {
        x,
        y,
        width,
        height,
        ..*frame
    }
}

#[cfg(test)]
mod tests {
    use ro_slides::{Group, ShapeId};

    use super::*;

    fn frame(x: i64, y: i64, width: i64, height: i64) -> Frame {
        let emu = |points: i64| points * EMU_PER_POINT;
        Frame {
            x: emu(x),
            y: emu(y),
            width: emu(width),
            height: emu(height),
            ..Frame::default()
        }
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn group_moves_and_scales_its_shapes() {
        let child = Shape {
            id: ShapeId(2),
            frame: frame(110, 110, 10, 10),
            ..Shape::default()
        };
        let group = Shape {
            id: ShapeId(1),
            frame: frame(50, 60, 200, 100),
            group: Some(Group {
                space: frame(100, 100, 100, 50),
                shapes: vec![child],
            }),
            ..Shape::default()
        };
        let shapes = [group];
        let placed = place(&shapes);
        assert_eq!(placed.len(), 2);
        assert_eq!(placed[1].rect, rect(70.0, 80.0, 20.0, 20.0));
        assert_eq!((placed[1].scale, placed[1].owner.id), (2.0, ShapeId(1)));
    }

    #[test]
    fn handles_change_the_right_side() {
        let area = rect(10.0, 10.0, 100.0, 50.0);
        assert_eq!(handle_at(&area, 10.0, 10.0, 3.0), Some((-1, -1)));
        assert_eq!(handle_at(&area, 111.0, 35.0, 3.0), Some((1, 0)));
        assert_eq!(handle_at(&area, 60.0, 35.0, 3.0), None);
        let start = frame(10, 10, 100, 50);
        let point = EMU_PER_POINT;
        let left = resize(&start, (-1, 0), 20 * point, 0, false);
        assert_eq!(left, frame(30, 10, 80, 50));
        let corner = resize(&start, (1, 1), 100 * point, 0, true);
        assert_eq!(corner, frame(10, 10, 200, 100));
        assert_eq!(
            resize(&start, (1, 1), -40 * point, 0, true),
            frame(10, 10, 60, 30)
        );
        let crushed = resize(&start, (-1, 0), 500 * point, 0, false);
        assert_eq!(
            (crushed.x + crushed.width, crushed.width),
            (110 * point, point)
        );
    }

    #[test]
    fn turned_group_carries_its_shapes() {
        let inner = Shape {
            frame: frame(100, 0, 20, 10),
            ..Shape::default()
        };
        let group = |rotation, flips| Shape {
            frame: Frame {
                rotation,
                flips,
                ..frame(0, 0, 120, 100)
            },
            group: Some(ro_slides::Group {
                space: frame(0, 0, 120, 100),
                shapes: vec![inner.clone()],
            }),
            ..Shape::default()
        };
        // Четверть оборота по часовой стрелке: правый верхний угол уходит вниз.
        let shapes = [group(5_400_000, (false, false))];
        let placed = place(&shapes)[1];
        let (x, y) = placed.rect.center();
        assert!(
            (x - 105.0).abs() < 1e-6 && (y - 100.0).abs() < 1e-6,
            "{x} {y}"
        );
        assert_eq!(placed.rotation, 90.0);
        let shapes = [group(0, (true, false))];
        let placed = place(&shapes)[1];
        assert_eq!(placed.rect.center(), (10.0, 5.0));
        assert_eq!(placed.flips, (true, false));
    }
}
