//! Нарисованное, которое можно показать в проекции.
//!
//! Фигуры egui плоские. Здесь они превращаются в треугольники, обрезаются по
//! своим рамкам, и каждая вершина получает новое место.

use egui::epaint::{ClippedShape, Mesh, Primitive, Vertex};
use egui::layers::ShapeIdx;
use egui::{Color32, Context, LayerId, Painter, Pos2, Rect, Shape, TextureId, pos2};

/// Треугольник с изображением делится, пока его сторона длиннее.
const SIDE: f32 = 40.0;
/// Больше раз один треугольник не делится.
const DEPTH: u8 = 10;

/// Рисунок, снятый со слоя.
pub struct Drawn {
    parts: Vec<Mesh>,
}

/// Куда поставить рисунок.
pub struct Placing<'a> {
    pub map: &'a dyn Fn(Pos2) -> Pos2,
    /// Проекция сохраняет параллельность: изображения делить не нужно.
    pub is_parallel: bool,
    /// Яркость: грань, отвёрнутая от света, темнее.
    pub light: f32,
}

impl Drawn {
    /// Снимает со слоя всё, что нарисовано после `start`. `edge` — рамка, за
    /// которую рисунок не выходит.
    pub fn take(ctx: &Context, layer: LayerId, start: ShapeIdx, edge: Rect) -> Self {
        let shapes: Vec<ClippedShape> = ctx.graphics_mut(|layers| {
            let list = layers.entry(layer);
            let shapes: Vec<ClippedShape> = list.all_entries().skip(start.0).cloned().collect();
            for at in start.0..start.0 + shapes.len() {
                list.reset_shape(ShapeIdx(at));
            }
            shapes
        });
        let drawn = ctx.tessellate(shapes, ctx.pixels_per_point());
        let parts = drawn.into_iter().filter_map(|part| match part.primitive {
            Primitive::Mesh(mesh) => Some(cropped(mesh, part.clip_rect.intersect(edge))),
            Primitive::Callback(_) | Primitive::Clear(_) => None,
        });
        Self {
            parts: parts.filter(|mesh| !mesh.is_empty()).collect(),
        }
    }

    /// Часть рисунка внутри рамки.
    pub fn part(&self, edge: Rect) -> Self {
        let parts = self.parts.iter().map(|mesh| cropped(mesh.clone(), edge));
        Self {
            parts: parts.filter(|mesh| !mesh.is_empty()).collect(),
        }
    }

    pub fn paint(&self, painter: &Painter, placing: &Placing<'_>) {
        for part in &self.parts {
            let mut mesh = match placing.is_parallel || part.texture_id == TextureId::default() {
                true => part.clone(),
                false => divided(part),
            };
            for vertex in &mut mesh.vertices {
                vertex.pos = (placing.map)(vertex.pos);
                vertex.color = lit(vertex.color, placing.light);
            }
            // Точка за спиной зрителя испортила бы весь рисунок.
            let is_sound = mesh.vertices.iter().all(|vertex| vertex.pos.is_finite());
            if is_sound {
                painter.add(Shape::mesh(mesh));
            }
        }
    }
}

fn lit(color: Color32, light: f32) -> Color32 {
    let part = |value: u8| (f32::from(value) * light.clamp(0.0, 1.0)).round() as u8;
    let [r, g, b, a] = color.to_array();
    Color32::from_rgba_premultiplied(part(r), part(g), part(b), a)
}

/// Вершина между двумя другими.
fn between(a: &Vertex, b: &Vertex, share: f32) -> Vertex {
    let part = |a: u8, b: u8| {
        let value = f32::from(a) + (f32::from(b) - f32::from(a)) * share;
        value.round() as u8
    };
    let (from, to) = (a.color.to_array(), b.color.to_array());
    let [r, g, b_, alpha] = std::array::from_fn(|at| part(from[at], to[at]));
    Vertex {
        pos: a.pos + (b.pos - a.pos) * share,
        uv: a.uv + (b.uv - a.uv) * share,
        color: Color32::from_rgba_premultiplied(r, g, b_, alpha),
    }
}

/// Оставляет только то, что внутри рамки.
fn cropped(mesh: Mesh, edge: Rect) -> Mesh {
    let is_whole = mesh.vertices.iter().all(|vertex| edge.contains(vertex.pos));
    if is_whole {
        return mesh;
    }
    let mut output = Mesh::with_texture(mesh.texture_id);
    if !edge.is_positive() {
        return output;
    }
    for corners in mesh.triangles() {
        let corners = corners.map(|at| mesh.vertices[at as usize]);
        let bounds = Rect::from_points(&corners.map(|corner| corner.pos));
        if edge.contains_rect(bounds) {
            push(&mut output, &corners);
        } else if edge.intersects(bounds) {
            push(&mut output, &clipped(corners.to_vec(), edge));
        }
    }
    output
}

/// Многоугольник, срезанный по четырём сторонам рамки.
fn clipped(mut shape: Vec<Vertex>, edge: Rect) -> Vec<Vertex> {
    let sides: [&dyn Fn(Pos2) -> f32; 4] = [
        &|at| at.x - edge.left(),
        &|at| edge.right() - at.x,
        &|at| at.y - edge.top(),
        &|at| edge.bottom() - at.y,
    ];
    for depth in sides {
        let mut kept = Vec::with_capacity(shape.len() + 1);
        for (at, now) in shape.iter().enumerate() {
            let next = &shape[(at + 1) % shape.len()];
            let (here, there) = (depth(now.pos), depth(next.pos));
            if here >= 0.0 {
                kept.push(*now);
            }
            if (here >= 0.0) != (there >= 0.0) {
                kept.push(between(now, next, here / (here - there)));
            }
        }
        shape = kept;
    }
    shape
}

/// Добавляет выпуклый многоугольник веером треугольников.
fn push(mesh: &mut Mesh, shape: &[Vertex]) {
    let start = mesh.vertices.len() as u32;
    mesh.vertices.extend_from_slice(shape);
    for at in 2..shape.len() as u32 {
        mesh.add_triangle(start, start + at - 1, start + at);
    }
}

/// Делит крупные треугольники: видеокарта растягивает изображение внутри
/// каждого равномерно, а перспектива — нет.
fn divided(mesh: &Mesh) -> Mesh {
    let mut output = Mesh::with_texture(mesh.texture_id);
    let mut rest: Vec<([Vertex; 3], u8)> = mesh
        .triangles()
        .map(|corners| (corners.map(|at| mesh.vertices[at as usize]), 0))
        .collect();
    while let Some(([a, b, c], depth)) = rest.pop() {
        let sides = [(a, b, c), (b, c, a), (c, a, b)];
        let length = |(from, to, _): &(Vertex, Vertex, Vertex)| (to.pos - from.pos).length();
        let longest = sides
            .into_iter()
            .max_by(|one, two| length(one).total_cmp(&length(two)));
        match longest {
            Some(side) if length(&side) > SIDE && depth < DEPTH => {
                let (from, to, other) = side;
                let middle = between(&from, &to, 0.5);
                rest.push(([from, middle, other], depth + 1));
                rest.push(([middle, to, other], depth + 1));
            }
            _ => push(&mut output, &[a, b, c]),
        }
    }
    output
}

/// Отражённый прямоугольник с текстурой под нижним краем повёрнутой фигуры.
/// `fade` — непрозрачность по доле расстояния от этого края.
pub(crate) fn mirrored(
    texture: TextureId,
    corners: [Pos2; 4],
    (bottom, height, gap): (f32, f32, f32),
    fade: &dyn Fn(f64) -> f64,
    opacity: f32,
) -> Mesh {
    const PARTS: usize = 24;
    let mut mesh = Mesh::with_texture(texture);
    let [left_top, right_top, right_bottom, left_bottom] = corners;
    for down in 0..=PARTS {
        for across in 0..=PARTS {
            let (u, v) = (across as f32 / PARTS as f32, down as f32 / PARTS as f32);
            let above = left_top + (right_top - left_top) * u;
            let below = left_bottom + (right_bottom - left_bottom) * u;
            let at = above + (below - above) * v;
            let from = bottom - at.y;
            let share = fade(f64::from(from / height.max(0.01))) as f32;
            // Тень и свечение ниже края в отражение не попадают.
            let share = if from < -0.5 { 0.0 } else { share };
            mesh.vertices.push(Vertex {
                pos: pos2(at.x, bottom + gap + from),
                uv: pos2(u, v),
                color: Color32::WHITE.gamma_multiply((share * opacity).clamp(0.0, 1.0)),
            });
        }
    }
    let row = PARTS as u32 + 1;
    for down in 0..PARTS as u32 {
        for across in 0..PARTS as u32 {
            let at = down * row + across;
            mesh.add_triangle(at, at + 1, at + row);
            mesh.add_triangle(at + 1, at + row + 1, at + row);
        }
    }
    mesh
}
