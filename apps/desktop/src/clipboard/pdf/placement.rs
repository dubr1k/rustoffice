//! Системный буфер передаёт пиксели без рамки PDF. Размер применяем только
//! к тому же изображению. Сам рисунок после копирования не храним.

use std::hash::{DefaultHasher, Hash, Hasher};

use egui::{Color32, ColorImage};
use image::RgbaImage;
use ro_pdf::{PdfSession, Rect};
use ro_shell::actions::{self, PicturePlace};

#[derive(Clone, Copy)]
pub(in crate::clipboard) struct Printed {
    digest: u64,
    width: f32,
    height: f32,
}

fn digest(size: [usize; 2], pixels: impl Iterator<Item = Color32>) -> u64 {
    let mut state = DefaultHasher::new();
    size.hash(&mut state);
    for color in pixels {
        color.hash(&mut state);
    }
    state.finish()
}

impl Printed {
    pub(super) fn new(image: &RgbaImage, rect: Rect) -> Self {
        let size = [image.width() as usize, image.height() as usize];
        let colors = image.pixels().map(|p| {
            let [r, g, b, a] = p.0;
            Color32::from_rgba_unmultiplied(r, g, b, a)
        });
        Self {
            digest: digest(size, colors),
            width: rect.width,
            height: rect.height,
        }
    }

    pub(in crate::clipboard) fn area(&self, image: &ColorImage, page: Rect) -> Option<Rect> {
        if self.digest != digest(image.resolution(), image.pixels().iter().copied()) {
            return None;
        }
        let width = self.width.min(page.width);
        let height = self.height.min(page.height);
        Some(Rect::new(
            (page.width - width) / 2.,
            (page.height - height) / 2.,
            width,
            height,
        ))
    }
}

/// Не закрываем предыдущую вставку следующей и не меняем страницу за пределами окна.
pub(in crate::clipboard) fn paste_at(session: &PdfSession, current: Option<usize>) -> PicturePlace {
    let selection = session.selection();
    let pages = &session.model().pages;
    if let Some(page) = current
        && page < pages.len()
        && page != selection.page
    {
        return PicturePlace::Page(page, None);
    }
    let area = selection.region.or_else(|| {
        let (PicturePlace::Mark(..), mut rect) = actions::pdf_picture(session)? else {
            return None;
        };
        let bounds = pages.get(selection.page)?.bounds();
        let offset = |value: f32, limit: f32| {
            if value + 12. <= limit {
                value + 12.
            } else {
                (value - 12.).max(0.)
            }
        };
        rect.x = offset(rect.x, bounds.width - rect.width);
        rect.y = offset(rect.y, bounds.height - rect.height);
        Some(rect)
    });
    PicturePlace::Page(selection.page, area)
}

#[test]
fn same_resolution_is_not_enough_to_inherit_print_size() {
    let image = RgbaImage::from_pixel(10, 5, image::Rgba([90, 2, 1, 150]));
    let source = Printed::new(&image, Rect::new(1., 2., 200., 100.));
    let page = Rect::new(0., 0., 120., 100.);
    let same = ColorImage::from_rgba_unmultiplied([10, 5], image.as_raw());
    let other = ColorImage::from_rgba_unmultiplied([10, 5], &[0; 200]);
    assert_eq!(source.area(&same, page), Some(page));
    assert_eq!(source.area(&other, page), None);
}
