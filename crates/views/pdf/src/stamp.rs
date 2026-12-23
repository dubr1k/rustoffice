//! Новые изображения на странице. Записанные в файл рисует отрисовщик PDF.

use std::sync::Arc;

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, pos2};
use ro_pdf::Picture;
use ro_view_kit::{Picture as Loaded, Pictures};

const SHADE: Color32 = Color32::from_rgba_premultiplied(0x30, 0x30, 0x30, 0x30);

#[derive(Default)]
pub(crate) struct Stamps {
    pictures: Pictures,
    /// Номер в этом списке — имя изображения. После отмены и новой вставки
    /// пометка получает прежний номер, а данные у неё уже другие.
    known: Vec<Arc<[u8]>>,
}

impl Stamps {
    pub fn paint(&mut self, painter: &Painter, rect: Rect, picture: &Picture) {
        let known = self.known.iter();
        let index = known
            .enumerate()
            .find(|(_, data)| Arc::ptr_eq(data, &picture.data));
        let index = index.map_or(self.known.len(), |(index, _)| index);
        if index == self.known.len() {
            self.known.push(Arc::clone(&picture.data));
        }
        let name = format!("stamp {index}");
        let loaded = self
            .pictures
            .get(painter.ctx(), &name, || Some(&picture.data));
        let Loaded::Ready(texture) = loaded else {
            painter.rect_filled(rect, 0.0, SHADE);
            return;
        };
        let around = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        let mut mesh = Mesh::with_texture(texture.id());
        for (place, (u, v)) in around.into_iter().zip(picture.corners()) {
            let uv: Pos2 = pos2(f32::from(u), f32::from(v));
            mesh.vertices.push(egui::epaint::Vertex {
                pos: place,
                uv,
                color: Color32::WHITE,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
}
