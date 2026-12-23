//! Стирание точек изображения внутри областей.

use std::io::Cursor;

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::content::TypedIter;
use hayro_interpret::kurbo::{Affine, BezPath, Rect};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageData, ImageDrawProps,
    InterpreterSettings, LumaData, SoftMask, interpret,
};
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};

use super::trace::{Drawn, Trace};
use super::{Obstacle, reason};
use crate::PdfError;
use crate::syntax::{Entries, Update};

/// Больше точек в памяти не разворачивается.
const MAX_POINTS: u64 = 1 << 28;
const QUALITY: u8 = 92;

/// Точки изображения.
enum Points {
    Colors(ImageData, Option<LumaData>),
    /// Трафарет: закрашенные места рисуются текущим цветом.
    Stencil(LumaData),
}

#[derive(Default)]
struct Reader {
    points: Option<Points>,
}

impl<'a> Device<'a> for Reader {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {}
    fn draw_image(&mut self, image: Image<'a, '_>, _: ImageDrawProps<'a>) {
        let points = &mut self.points;
        match image {
            Image::Raster(image) => image.with_rgba(
                |colors, shade| *points = Some(Points::Colors(colors, shade)),
                None,
            ),
            Image::Stencil(image) => {
                image.with_stencil(|mask, _| *points = Some(Points::Stencil(mask)), None);
            }
        }
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Где лежат точки: сетка изображения на странице.
struct Grid {
    place: Affine,
    width: u32,
    height: u32,
    /// Во сколько раз точка сетки больше точки изображения.
    scale: (f32, f32),
}

impl Grid {
    /// Номера точек, которые задевают области.
    fn hit(&self, areas: &[Rect]) -> Vec<usize> {
        let (across, down) = (f64::from(self.scale.0), f64::from(self.scale.1));
        let place = self.place * Affine::scale_non_uniform(across, down);
        let mut output = Vec::new();
        let back = place.inverse();
        for area in areas {
            // Только строки и столбцы, до которых область дотягивается.
            let near = back.transform_rect_bbox(*area);
            let range = |from: f64, to: f64, count: u32| {
                let count = f64::from(count);
                let from = (from.floor() - 1.0).clamp(0.0, count) as u32;
                from..(to.ceil() + 1.0).clamp(0.0, count) as u32
            };
            for y in range(near.y0, near.y1, self.height) {
                for x in range(near.x0, near.x1, self.width) {
                    let (left, top) = (f64::from(x), f64::from(y));
                    let cell = Rect::new(left, top, left + 1.0, top + 1.0);
                    let cell = place.transform_rect_bbox(cell);
                    let is_hit = cell.x0 < area.x1
                        && cell.x1 > area.x0
                        && cell.y0 < area.y1
                        && cell.y1 > area.y0;
                    if is_hit {
                        output.push(y as usize * self.width as usize + x as usize);
                    }
                }
            }
        }
        output
    }
}

fn wipe(data: &mut [u8], parts: usize, hit: &[usize]) {
    for at in hit {
        if let Some(point) = data.get_mut(at * parts..(at + 1) * parts) {
            point.fill(0);
        }
    }
}

fn unreadable() -> Obstacle {
    reason(
        "изображение не читается, поэтому стереть его часть нельзя",
        "the image cannot be read, so a part of it cannot be erased",
    )
}

/// Записывает изображение без точек внутри областей и возвращает ссылку.
pub(super) fn image(
    trace: &Trace<'_>,
    drawn: &Drawn,
    areas: &[Rect],
    update: &mut Update,
) -> Result<Result<String, Obstacle>, PdfError> {
    let turn = drawn.place.determinant();
    let size = drawn.shape.width() * drawn.shape.height();
    if !turn.is_finite() || turn.abs() < 1e-12 || size > MAX_POINTS as f64 {
        return Ok(Err(unreadable()));
    }
    let own = &trace.layers[drawn.layer];
    let mut context = Context::new(
        Affine::IDENTITY,
        trace.area,
        &trace.cache,
        trace.xref,
        InterpreterSettings::default(),
    );
    let mut reader = Reader::default();
    let show = &own.data[own.operators[drawn.operator].range()];
    let content = TypedIter::new(show);
    interpret(content, &own.resources, &mut context, &mut reader);

    let grid = |width: u32, height: u32, scale: (f32, f32)| Grid {
        place: drawn.place * Affine::translate(drawn.shape.origin().to_vec2()),
        width,
        height,
        scale,
    };
    let mut entries = Entries::default();
    entries.set("Type", "/XObject");
    entries.set("Subtype", "/Image");
    let sized = |entries: &mut Entries, width: u32, height: u32| {
        entries.set("Width", width.to_string());
        entries.set("Height", height.to_string());
    };
    let link = match reader.points {
        None => return Ok(Err(unreadable())),
        Some(Points::Stencil(mut mask)) => {
            let hit = grid(mask.width, mask.height, mask.scale_factors).hit(areas);
            wipe(&mut mask.data, 1, &hit);
            sized(&mut entries, mask.width, mask.height);
            entries.set("ImageMask", "true");
            entries.set("BitsPerComponent", "1");
            // Единица закрашивает точку.
            entries.set("Decode", "[1 0]");
            let rows = mask.data.chunks(mask.width.max(1) as usize);
            let bits: Vec<u8> = rows.flat_map(packed).collect();
            update.add_stream(entries, &bits)
        }
        Some(Points::Colors(colors, shade)) => {
            let hit = grid(colors.width(), colors.height(), colors.scale_factors()).hit(areas);
            sized(&mut entries, colors.width(), colors.height());
            entries.set("BitsPerComponent", "8");
            if colors.interpolate() {
                entries.set("Interpolate", "true");
            }
            if let Some(mut shade) = shade {
                // Прозрачность повторяет очертания, поэтому стирается тоже.
                let hit = grid(shade.width, shade.height, shade.scale_factors).hit(areas);
                wipe(&mut shade.data, 1, &hit);
                let mut mask = Entries::default();
                mask.set("Type", "/XObject");
                mask.set("Subtype", "/Image");
                sized(&mut mask, shade.width, shade.height);
                mask.set("BitsPerComponent", "8");
                mask.set("ColorSpace", "/DeviceGray");
                entries.set("SMask", update.add_stream(mask, &shade.data));
            }
            let (width, height) = (colors.width(), colors.height());
            let (mut data, parts, space, kind) = match colors {
                ImageData::Rgb(own) => (own.data, 3, "/DeviceRGB", ExtendedColorType::Rgb8),
                ImageData::Luma(own) => (own.data, 1, "/DeviceGray", ExtendedColorType::L8),
            };
            wipe(&mut data, parts, &hit);
            entries.set("ColorSpace", space);
            match is_photo(trace, drawn) {
                // Снимок без сжатия с потерями вырос бы в десятки раз.
                true => {
                    let mut bytes = Vec::new();
                    let encoder = JpegEncoder::new_with_quality(Cursor::new(&mut bytes), QUALITY);
                    let done = encoder.write_image(&data, width, height, kind);
                    if done.is_err() {
                        return Ok(Err(unreadable()));
                    }
                    update.add_packed(entries, "/DCTDecode", &bytes)
                }
                false => update.add_stream(entries, &data),
            }
        }
    };
    Ok(Ok(link))
}

/// Восемь точек трафарета в одном байте.
fn packed(row: &[u8]) -> Vec<u8> {
    let bytes = row.chunks(8).map(|points| {
        let bits = points.iter().enumerate();
        bits.fold(0_u8, |byte, (at, value)| {
            byte | u8::from(*value > 127) << (7 - at)
        })
    });
    bytes.collect()
}

/// Сжато ли изображение способом для фотографий.
fn is_photo(trace: &Trace<'_>, drawn: &Drawn) -> bool {
    let stream = trace.stream(drawn.layer, drawn.operator);
    let filter = stream.and_then(|stream| super::raw(stream.dict(), "Filter"));
    let filter = filter.unwrap_or_default();
    // Короткие имена бывают только у изображений внутри содержимого.
    let has = |name: &[u8]| filter.windows(name.len()).any(|part| part == name);
    has(b"DCTDecode") || has(b"JPXDecode")
}
