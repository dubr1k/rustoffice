//! Изображения, которые вид передал egui.

use std::collections::HashMap;
use std::sync::Arc;

use egui::TextureId;
use egui::epaint::{Color32, ColorImage, ImageData, textures::TexturesDelta};
use ro_paper::Pixels;

#[derive(Default)]
pub(crate) struct Textures {
    images: HashMap<TextureId, Arc<ColorImage>>,
    /// Точки без умножения на прозрачность, по оттенку.
    ready: HashMap<(TextureId, [u8; 3]), Arc<Pixels>>,
}

impl Textures {
    /// Принимает новые и изменённые изображения кадра.
    pub fn apply(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            // Растр букв не нужен: в файл идут контуры из шрифта.
            if *id == TextureId::default() {
                continue;
            }
            self.ready.retain(|(known, _), _| known != id);
            for change in changes {
                let ImageData::Color(image) = &change.image;
                match change.pos {
                    None => {
                        self.images.insert(*id, Arc::clone(image));
                    }
                    Some(corner) => {
                        if let Some(whole) = self.images.get_mut(id) {
                            patch(Arc::make_mut(whole), image, corner);
                        }
                    }
                }
            }
        }
    }

    pub fn release(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.images.remove(id);
            self.ready.retain(|(known, _), _| known != id);
        }
    }

    /// Изображение целиком. Белый оттенок оставляет цвета прежними.
    pub fn pixels(&mut self, id: TextureId, tint: [u8; 3]) -> Option<Arc<Pixels>> {
        if let Some(known) = self.ready.get(&(id, tint)) {
            return Some(Arc::clone(known));
        }
        let pixels = Arc::new(plain(self.images.get(&id)?, tint)?);
        self.ready.insert((id, tint), Arc::clone(&pixels));
        Some(pixels)
    }
}

fn patch(whole: &mut ColorImage, part: &ColorImage, [left, top]: [usize; 2]) {
    let [width, height] = whole.resolution();
    let [part_width, part_height] = part.resolution();
    if left + part_width > width || top + part_height > height || part_width == 0 {
        return;
    }
    let rows = part.pixels().chunks_exact(part_width);
    for (index, row) in rows.enumerate() {
        let start = (top + index) * width + left;
        whole.pixels_mut()[start..start + part_width].copy_from_slice(row);
    }
}

pub(crate) fn plain(image: &ColorImage, tint: [u8; 3]) -> Option<Pixels> {
    let [width, height] = image.resolution();
    let mut rgba = Vec::with_capacity(image.pixels().len() * 4);
    for pixel in image.pixels() {
        rgba.extend(tinted(*pixel, tint));
    }
    Pixels::new(width.try_into().ok()?, height.try_into().ok()?, rgba)
}

fn tinted(pixel: Color32, tint: [u8; 3]) -> [u8; 4] {
    let [red, green, blue, alpha] = pixel.to_srgba_unmultiplied();
    let part = |value: u8, tint: u8| (u16::from(value) * u16::from(tint) / 255) as u8;
    [
        part(red, tint[0]),
        part(green, tint[1]),
        part(blue, tint[2]),
        alpha,
    ]
}
