//! Растр рисунка SVG. Сценариев и анимации у библиотеки нет, а чтение других
//! файлов по ссылкам отключено здесь.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Color32, ColorImage};
use image::ImageReader;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::{Database, ID, Source};
use resvg::usvg::{
    FontFamily, FontResolver, FontStyle, ImageHrefResolver, ImageKind, Options, Tree,
};

use crate::fonts::{SystemFonts, Wanted};

/// Предел файла.
const MAX_FILE: usize = 32 << 20;
/// Вложенность узлов. Разбор рекурсивный.
const MAX_DEPTH: u32 = 128;
/// Где искать корневой узел: перед ним бывают пояснения и описание типа.
const HEAD: usize = 4096;
/// Больше точек по стороне не нужно: на листе это 200 на дюйм.
const MAX_SIDE: f32 = 2400.0;
/// Точек растра в точке рисунка. Мелкий значок могут растянуть.
const MAX_SCALE: f32 = 8.0;
/// Сторона растра внутри рисунка.
const MAX_INNER: u32 = 8192;

pub(crate) fn is_known(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(HEAD)];
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let head = head.trim_ascii_start();
    head.starts_with(b"<") && head.windows(4).any(|part| part == b"<svg")
}

pub(crate) fn raster(bytes: &[u8], max_side: u32) -> Option<ColorImage> {
    if bytes.len() > MAX_FILE {
        return None;
    }
    let library = Mutex::new(Library::new());
    let tree = Tree::from_data(bytes, &options(&library)).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let most = MAX_SIDE.min(max_side as f32);
    let scale = (most / width.max(height)).min(MAX_SCALE);
    let side = |length: f32| (length * scale).ceil().clamp(1.0, most) as u32;
    let mut target = Pixmap::new(side(width), side(height))?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut target.as_mut(),
    );
    let size = [target.width() as usize, target.height() as usize];
    let points = target.data().as_chunks::<4>().0.iter();
    let points = points.map(|[r, g, b, a]| Color32::from_rgba_premultiplied(*r, *g, *b, *a));
    let image = ColorImage::new(size, points.collect());
    Some(image.with_source_size(egui::vec2(width, height)))
}

fn options(library: &Mutex<Library>) -> Options<'_> {
    let known = || library.lock().unwrap_or_else(PoisonError::into_inner);
    Options {
        max_depth: MAX_DEPTH,
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, data, _| inner(data)),
            // Ссылки на файлы и адреса не открываются.
            resolve_string: Box::new(|_, _| None),
        },
        font_resolver: FontResolver {
            select_font: Box::new(move |font, database| {
                let is_italic = font.style() != FontStyle::Normal;
                known().select(font.families(), font.weight() >= 600, is_italic, database)
            }),
            select_fallback: Box::new(move |symbol, used, database| {
                known().spare(symbol, used, database)
            }),
        },
        ..Options::default()
    }
}

/// Растр, записанный внутри рисунка. Вложенный SVG не поддержан.
fn inner(data: Arc<Vec<u8>>) -> Option<ImageKind> {
    let reader = ImageReader::new(Cursor::new(data.as_slice()));
    let reader = reader.with_guessed_format().ok()?;
    let format = reader.format()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if width > MAX_INNER || height > MAX_INNER {
        return None;
    }
    match format {
        image::ImageFormat::Png => Some(ImageKind::PNG(data)),
        image::ImageFormat::Jpeg => Some(ImageKind::JPEG(data)),
        image::ImageFormat::Gif => Some(ImageKind::GIF(data)),
        image::ImageFormat::WebP => Some(ImageKind::WEBP(data)),
        _ => None,
    }
}

/// Системные шрифты, которые понадобились рисунку.
struct Library {
    system: SystemFonts,
    /// Номер файла у системы и номер шрифта в нём.
    known: HashMap<(u64, u32), ID>,
}

impl Library {
    fn new() -> Self {
        Self {
            system: SystemFonts::new(),
            known: HashMap::new(),
        }
    }

    fn select(
        &mut self,
        families: &[FontFamily],
        is_bold: bool,
        is_italic: bool,
        database: &mut Arc<Database>,
    ) -> Option<ID> {
        let names = families.iter().map(|family| match family {
            FontFamily::Named(name) => name.as_str(),
            FontFamily::Serif => "serif",
            FontFamily::Monospace => "monospace",
            _ => "sans-serif",
        });
        let names: Vec<&str> = names.collect();
        let installed = names.iter().find(|name| self.system.has(name));
        let name = installed.or(names.first()).copied().unwrap_or_default();
        self.load(&Wanted::new(name, is_bold, is_italic), "g", database)
    }

    /// Другой шрифт, в котором есть этот символ.
    fn spare(&mut self, symbol: char, used: &[ID], database: &mut Arc<Database>) -> Option<ID> {
        let wanted = Wanted::new("", false, false);
        let found = self.load(&wanted, symbol.encode_utf8(&mut [0; 4]), database)?;
        (!used.contains(&found)).then_some(found)
    }

    fn load(&mut self, wanted: &Wanted, sample: &str, database: &mut Arc<Database>) -> Option<ID> {
        let font = self.system.find(wanted, sample)?;
        let key = (font.blob.id(), font.index);
        if let Some(id) = self.known.get(&key) {
            return Some(*id);
        }
        let (bytes, _) = font.blob.into_raw_parts();
        let database = Arc::make_mut(database);
        let added = database.load_font_source(Source::Binary(bytes));
        let mut added = added.into_iter();
        let id = added.find(|id| {
            let face = database.face(*id);
            face.is_some_and(|face| face.index == font.index)
        })?;
        self.known.insert(key, id);
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_is_shown_and_links_are_not_followed() {
        let text = br##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="10">
<rect width="10" height="10" fill="#c80000"/>
<image x="10" width="10" height="10" xlink:href="/etc/passwd"/>
</svg>"##;
        assert!(is_known(text));
        let image = raster(text, 20).unwrap();
        assert_eq!(image.resolution(), [20, 10]);
        let at = |x: usize| image.pixels()[5 * image.width() + x].to_array();
        assert_eq!(at(4), [200, 0, 0, 255]);
        assert_eq!(at(15), [0; 4]);
        assert!(!is_known(b"<html></html>"));
        assert!(raster(b"<svg", 20).is_none());
    }

    #[test]
    fn deep_nesting_is_refused() {
        let mut text =
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">"#.to_owned();
        text.push_str(&"<g>".repeat(50_000));
        text.push_str(&"</g>".repeat(50_000));
        text.push_str("</svg>");
        assert!(raster(text.as_bytes(), 20).is_none());
    }
}
