//! Изображения из документа. Распаковка идёт в отдельном потоке.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

use crate::{metafile, svg};
use ro_shapes::Correction;

/// Предел стороны. Фото с камеры помещается, а бомба в 60 000 точек — нет.
const MAX_SIDE: u32 = 16_384;
const MAX_BYTES: u64 = 256 << 20;
/// Когда снова спросить о распаковке. Страницы для печати ждут её по этому же
/// признаку.
pub(crate) const SOON: Duration = Duration::from_millis(30);

enum Entry {
    Loading(Receiver<Option<ColorImage>>),
    Ready(TextureHandle),
    Unsupported,
}

#[derive(Clone)]
pub enum Picture {
    Loading,
    Ready(TextureHandle),
    /// Формат не распознан или файл повреждён.
    Unsupported,
}

/// Больше этого для заливки фигуры не нужно.
const FILL_SIDE: u32 = 1600;

enum Pixels {
    Loading(Receiver<Option<ColorImage>>),
    Ready(Option<Arc<ColorImage>>),
}

/// Изображения одного документа по имени части.
#[derive(Default)]
pub struct Pictures {
    entries: HashMap<String, HashMap<Correction, (u64, Entry)>>,
    /// Точки изображений, которыми заливают фигуры с контуром.
    pixels: HashMap<String, Pixels>,
}

impl Pictures {
    /// Точки изображения для заливки. `None`, пока идёт распаковка или если
    /// формат не поддерживается.
    pub fn pixels<'a>(
        &mut self,
        ctx: &Context,
        name: &str,
        bytes: impl FnOnce() -> Option<&'a [u8]>,
    ) -> Option<Arc<ColorImage>> {
        if !self.pixels.contains_key(name) {
            let started = bytes().and_then(|bytes| {
                start(ctx, name, bytes.to_vec(), FILL_SIDE, Correction::default())
            });
            let entry = started.map_or(Pixels::Ready(None), Pixels::Loading);
            self.pixels.insert(name.to_owned(), entry);
        }
        let entry = self.pixels.get_mut(name)?;
        if let Pixels::Loading(receiver) = entry {
            match receiver.try_recv() {
                Ok(image) => *entry = Pixels::Ready(image.map(Arc::new)),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(SOON);
                    return None;
                }
                Err(TryRecvError::Disconnected) => *entry = Pixels::Ready(None),
            }
        }
        match entry {
            Pixels::Ready(image) => image.clone(),
            Pixels::Loading(_) => None,
        }
    }

    pub fn get<'a>(
        &mut self,
        ctx: &Context,
        name: &str,
        bytes: impl FnOnce() -> Option<&'a [u8]>,
    ) -> Picture {
        self.corrected(ctx, name, Correction::default(), bytes)
    }

    pub fn corrected<'a>(
        &mut self,
        ctx: &Context,
        name: &str,
        correction: Correction,
        bytes: impl FnOnce() -> Option<&'a [u8]>,
    ) -> Picture {
        let frame = ctx.cumulative_frame_nr();
        if !self.entries.contains_key(name) {
            self.entries.insert(name.to_owned(), HashMap::new());
        }
        let Some(variants) = self.entries.get_mut(name) else {
            return Picture::Unsupported;
        };
        // Сохраняем варианты, которые нужны соседним рамкам, и освобождаем
        // текстуры от предыдущих правок этого же рисунка.
        if variants.len() > 1 {
            variants
                .retain(|key, (last, _)| *key == correction || frame.saturating_sub(*last) <= 1);
        }
        let (last, entry) = variants.entry(correction).or_insert_with(|| {
            let side = ctx.input(|input| input.max_texture_side) as u32;
            let load = bytes().and_then(|bytes| start(ctx, name, bytes.to_vec(), side, correction));
            (frame, load.map_or(Entry::Unsupported, Entry::Loading))
        });
        *last = frame;
        if let Entry::Loading(receiver) = entry {
            match receiver.try_recv() {
                Ok(Some(image)) => {
                    let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
                    *entry = Entry::Ready(texture);
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(SOON);
                    return Picture::Loading;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => *entry = Entry::Unsupported,
            }
        }
        match entry {
            Entry::Ready(texture) => Picture::Ready(texture.clone()),
            _ => Picture::Unsupported,
        }
    }
}

fn start(
    ctx: &Context,
    name: &str,
    bytes: Vec<u8>,
    side: u32,
    correction: Correction,
) -> Option<Receiver<Option<ColorImage>>> {
    let (sender, receiver) = channel();
    let ctx = ctx.clone();
    let work = move || {
        let image = std::panic::catch_unwind(|| {
            let mut image = decode(&bytes, side, Turn::Stored)?;
            if correction != Correction::default() {
                let table = correction.channels();
                for pixel in image.pixels_mut() {
                    *pixel = adjust(*pixel, &table);
                }
            }
            Some(image)
        })
        .ok()
        .flatten();
        if sender.send(image).is_ok() {
            ctx.request_repaint_after(Duration::ZERO);
        }
    };
    let thread = std::thread::Builder::new().name(format!("picture {}", name.replace('\0', "")));
    thread.spawn(work).ok().map(|_| receiver)
}

/// Цвет хранится с предварительным умножением на прозрачность.
pub(crate) fn adjust(pixel: egui::Color32, table: &[u8; 256]) -> egui::Color32 {
    let [r, g, b, a] = pixel.to_srgba_unmultiplied();
    egui::Color32::from_rgba_unmultiplied(
        table[r as usize],
        table[g as usize],
        table[b as usize],
        a,
    )
}

/// Как стоит снимок с камеры.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Как записаны точки. Поворот задаёт сам документ.
    Stored,
    /// По отметке EXIF, как в браузере.
    Upright,
}

/// Форматы, которые показываются. У анимации виден первый кадр.
const KNOWN: [ImageFormat; 6] = [
    ImageFormat::Png,
    ImageFormat::Jpeg,
    ImageFormat::Tiff,
    ImageFormat::Gif,
    ImageFormat::Bmp,
    ImageFormat::WebP,
];

/// Распаковывает изображение. Размер до уменьшения остаётся в `source_size`.
pub(crate) fn decode(bytes: &[u8], max_side: u32, turn: Turn) -> Option<ColorImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !reader.format().is_some_and(|own| KNOWN.contains(&own)) {
        // Векторные рисунки бывают сжаты: `.svgz`, `.emz`, `.wmz`.
        let bytes = ro_metafile::unpack(bytes)?;
        if svg::is_known(&bytes) {
            return svg::raster(&bytes, max_side);
        }
        let drawing = ro_metafile::read(&bytes)?;
        return metafile::raster(&drawing, max_side);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAX_BYTES {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation.filter(|_| turn == Turn::Upright) {
        image.apply_orientation(orientation);
    }
    let source = egui::vec2(image.width() as f32, image.height() as f32);
    if image.width().max(image.height()) > max_side {
        image = image.thumbnail(max_side, max_side);
    }
    let image = image.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(image.with_source_size(source))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        let mut target = Cursor::new(&mut bytes);
        image.write_to(&mut target, ImageFormat::Png).unwrap();
        bytes
    }

    #[test]
    fn large_pictures_shrink_and_damaged_are_refused() {
        let image = decode(&png(40, 20), 10, Turn::Stored).unwrap();
        assert_eq!(image.resolution(), [10, 5]);
        let bytes = png(8, 8);
        assert!(decode(&bytes[..bytes.len() / 2], 100, Turn::Stored).is_none());
        assert!(decode(b"GIF89a", 100, Turn::Stored).is_none());
    }

    #[test]
    fn office_picture_formats_are_shown() {
        let image = image::RgbImage::from_pixel(6, 4, image::Rgb([200, 30, 30]));
        for format in KNOWN {
            let mut bytes = Vec::new();
            let mut target = Cursor::new(&mut bytes);
            image.write_to(&mut target, format).unwrap();
            let shown = decode(&bytes, 100, Turn::Stored);
            assert_eq!(shown.unwrap().resolution(), [6, 4], "{format:?}");
        }
    }
}

#[test]
fn brightness_preserves_alpha() {
    let white = Correction {
        brightness: 100000,
        contrast: 0,
    }
    .channels();
    for a in [0, 64, 255] {
        let pixel = egui::Color32::from_rgba_unmultiplied(13, 44, 55, a);
        assert_eq!(adjust(pixel, &white).to_array(), [a; 4]);
    }
}
