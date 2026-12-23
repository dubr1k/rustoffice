//! Сетки треугольников: изображения и плавные заливки.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, TextureId};
use ro_paper::{Drawing, Matrix, Picture, Step};

use super::{Converter, color, point};

/// Расхождение в пунктах, при котором части изображения считаются одним.
const NEAR: f32 = 0.05;

fn outline(corners: &[Vertex; 3]) -> [Step; 4] {
    let [first, second, third] = corners.map(|vertex| point(vertex.pos));
    [
        Step::Move(first),
        Step::Line(second),
        Step::Line(third),
        Step::Close,
    ]
}

/// Часть изображения с одним преобразованием и цветом.
struct Part {
    place: Matrix,
    tint: Color32,
    cut: Vec<Step>,
}

impl Part {
    fn continues(&self, corners: &[Vertex; 3]) -> bool {
        let is_near = |vertex: &Vertex| {
            let [x, y] = self.place.apply(point(vertex.uv));
            (x - vertex.pos.x).abs() < NEAR && (y - vertex.pos.y).abs() < NEAR
        };
        corners[0].color == self.tint && corners.iter().all(is_near)
    }
}

impl Converter<'_> {
    pub(super) fn mesh(&mut self, mesh: &Mesh) {
        let mut parts: Vec<Part> = Vec::new();
        for indices in mesh.indices.as_chunks::<3>().0 {
            let corner = |index: usize| mesh.vertices.get(indices[index] as usize).copied();
            let (Some(first), Some(second), Some(third)) = (corner(0), corner(1), corner(2)) else {
                continue;
            };
            let corners = [first, second, third];
            let is_plain = mesh.texture_id == TextureId::default()
                || corners.iter().all(|vertex| vertex.uv == WHITE_UV);
            if is_plain {
                self.triangle(&corners);
                continue;
            }
            if let Some(last) = parts.last_mut()
                && last.continues(&corners)
            {
                last.cut.extend(outline(&corners));
                continue;
            }
            let from = corners.map(|vertex| point(vertex.uv));
            let to = corners.map(|vertex| point(vertex.pos));
            if let Some(place) = Matrix::between(from, to) {
                parts.push(Part {
                    place,
                    tint: first.color,
                    cut: outline(&corners).to_vec(),
                });
            }
        }
        for part in parts {
            self.picture(mesh.texture_id, part.tint, Some(part.place), part.cut);
        }
    }

    /// Треугольник одного цвета. Плавный переход заменён средним: сетка
    /// мелкая, и разница между соседями незаметна.
    fn triangle(&mut self, corners: &[Vertex; 3]) {
        let mut sum = [0_u16; 4];
        for vertex in corners {
            for (sum, part) in sum.iter_mut().zip(vertex.color.to_array()) {
                *sum += u16::from(part);
            }
        }
        let [red, green, blue, alpha] = sum.map(|part| (part / 3) as u8);
        if alpha > 0 {
            let mean = Color32::from_rgba_premultiplied(red, green, blue, alpha);
            self.contour(outline(corners).to_vec(), Some(color(mean)), None);
        }
    }

    /// Изображение, видимое внутри контура `cut`.
    pub(super) fn picture(
        &mut self,
        texture: TextureId,
        tint: Color32,
        place: Option<Matrix>,
        cut: Vec<Step>,
    ) {
        let [red, green, blue, alpha] = color(tint);
        let pixels = self.textures.pixels(texture, [red, green, blue]);
        let (Some(pixels), Some(place)) = (pixels, place) else {
            self.has_losses = true;
            return;
        };
        self.push(Drawing::Picture(Picture {
            pixels,
            place,
            cut: Some(cut),
            opacity: f32::from(alpha) / 255.0,
        }));
    }
}
