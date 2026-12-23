//! Шрифты и изображения, общие для всех страниц. Каждое записывается один раз.

use std::collections::HashMap;
use std::sync::Arc;

use krilla::image::Image;
use krilla::text::{Font, Tag};
use ro_paper::{Face, Pixels};

#[derive(Default)]
pub(super) struct Resources {
    fonts: Vec<(Arc<Face>, Option<Font>)>,
    /// По месту точек в памяти: одно изображение приходит на страницы общей
    /// ссылкой. Она хранится рядом, поэтому адрес не достанется другому.
    images: HashMap<usize, (Arc<Pixels>, Image)>,
}

impl Resources {
    /// `None` — файл шрифта повреждён.
    pub fn font(&mut self, face: &Arc<Face>) -> Option<Font> {
        let known = self.fonts.iter();
        let mut known = known.filter(|(own, _)| Arc::ptr_eq(own, face) || own == face);
        if let Some((_, font)) = known.next() {
            return font.clone();
        }
        let data = Arc::clone(&face.data).into();
        let axes: Vec<_> = face
            .axes
            .iter()
            .map(|(tag, value)| (Tag::new(tag), *value))
            .collect();
        let font = match axes.is_empty() {
            true => Font::new(data, face.index),
            false => Font::new_variable(data, face.index, &axes),
        };
        self.fonts.push((Arc::clone(face), font.clone()));
        font
    }

    pub fn image(&mut self, pixels: &Arc<Pixels>) -> Image {
        let key = Arc::as_ptr(pixels).addr();
        let entry = self.images.entry(key).or_insert_with(|| {
            let (width, height) = pixels.size();
            let image = Image::from_rgba8(pixels.rgba().to_vec(), width, height);
            (Arc::clone(pixels), image)
        });
        entry.1.clone()
    }
}
