//! Растр рисунка Windows (WMF и EMF).

mod letters;

use std::sync::Arc;

use egui::{Color32, ColorImage};
use ro_metafile::{Dash, Drawing, Fill, Matrix, Pixels, Shape, Step, Stroke};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{self, Affine, BezPath, Cap, Join, Point, Rect, Shape as _};
use vello_cpu::peniko::{self, ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, PaintType, Pixmap, RenderContext, RenderSettings, Resources};

use crate::SCREEN_PER_POINT;
use crate::vector::length;
use letters::Typefaces;

/// Больше точек по стороне не нужно: на листе это 200 на дюйм.
const MAX_SIDE: f64 = 2400.0;
/// Точек в пункте. Мелкий рисунок могут растянуть.
const MAX_SCALE: f64 = 8.0;
/// Дальше от рисунка координаты не различаются.
const FAR: f64 = 1.0e6;
/// Больше штрихов на линии не различить, а память они занимают.
const MOST_DASHES: f64 = 20_000.0;

pub(crate) fn raster(drawing: &Drawing, max_side: u32) -> Option<ColorImage> {
    let (width, height) = drawing.size;
    let most = MAX_SIDE.min(f64::from(max_side));
    let scale = (most / width.max(height)).min(MAX_SCALE);
    let side = |length: f64| (length * scale).ceil().clamp(1.0, most) as u16;
    let size = (side(width), side(height));
    let mut brush = Brush::new(size, scale);
    for item in &drawing.items {
        brush.clip(&item.clips);
        match &item.shape {
            Shape::Path {
                steps,
                fill,
                stroke,
            } => brush.path(&brush.outline(steps), *fill, *stroke),
            Shape::Picture { pixels, place } => brush.picture(pixels, *place),
            Shape::Text(text) => letters::write(&mut brush, text),
        }
    }
    let pixels = brush.finish();
    let points = pixels.data_as_u8_slice().as_chunks::<4>().0.iter();
    let points = points.map(|[r, g, b, a]| Color32::from_rgba_premultiplied(*r, *g, *b, *a));
    let image = ColorImage::new([usize::from(size.0), usize::from(size.1)], points.collect());
    let natural = egui::vec2(width as f32, height as f32) * SCREEN_PER_POINT;
    Some(image.with_source_size(natural))
}

/// Рисует в точках растра.
struct Brush {
    ctx: RenderContext,
    size: (u16, u16),
    scale: f64,
    clips: Vec<Arc<[Step]>>,
    faces: Typefaces,
}

fn affine(place: Matrix) -> Affine {
    Affine::new(place.0)
}

fn paint([red, green, blue]: [u8; 3]) -> PaintType {
    AlphaColor::<Srgb>::from_rgba8(red, green, blue, 255).into()
}

impl Brush {
    fn new(size: (u16, u16), scale: f64) -> Self {
        let settings = RenderSettings {
            num_threads: 0,
            ..RenderSettings::default()
        };
        Self {
            ctx: RenderContext::new_with(size.0, size.1, settings),
            size,
            scale,
            clips: Vec::new(),
            faces: Typefaces::default(),
        }
    }

    /// Контур в точках растра.
    fn outline(&self, steps: &[Step]) -> BezPath {
        let at = |[x, y]: [f64; 2]| {
            let far = |part: f64| (part * self.scale).clamp(-FAR, FAR);
            Point::new(far(x), far(y))
        };
        let mut path = BezPath::new();
        let mut is_open = false;
        for step in steps {
            // Контур без начала начинается с первой же точки.
            if let Step::Line(to) | Step::Curve(_, _, to) = step
                && !is_open
            {
                path.move_to(at(*to));
                is_open = true;
            }
            match *step {
                Step::Move(to) => path.move_to(at(to)),
                Step::Line(to) => path.line_to(at(to)),
                Step::Curve(one, two, to) => path.curve_to(at(one), at(two), at(to)),
                Step::Close if is_open => path.close_path(),
                Step::Close => {}
            }
            is_open = !matches!(step, Step::Close);
        }
        path
    }

    /// Меняет границы видимого, если они не те же, что у прошлой фигуры.
    fn clip(&mut self, clips: &[Arc<[Step]>]) {
        let is_same = clips.len() == self.clips.len()
            && clips
                .iter()
                .zip(&self.clips)
                .all(|(one, two)| Arc::ptr_eq(one, two));
        if is_same {
            return;
        }
        for _ in &self.clips {
            self.ctx.pop_clip();
        }
        self.ctx.set_fill_rule(peniko::Fill::NonZero);
        for clip in clips {
            self.ctx.push_clip_path(&self.outline(clip));
        }
        self.clips = clips.to_vec();
    }

    fn path(&mut self, path: &BezPath, fill: Option<Fill>, stroke: Option<Stroke>) {
        if let Some(fill) = fill {
            self.ctx.set_fill_rule(match fill.is_even_odd {
                true => peniko::Fill::EvenOdd,
                false => peniko::Fill::NonZero,
            });
            self.ctx.set_paint(paint(fill.color));
            self.ctx.fill_path(path);
        }
        if let Some(stroke) = stroke {
            self.stroke(path, stroke);
        }
    }

    fn stroke(&mut self, path: &BezPath, stroke: Stroke) {
        // Тонкая линия не тоньше точки экрана при обычном масштабе.
        let least = (self.scale * 0.5).max(1.0);
        let width = (stroke.width * self.scale).clamp(least, FAR);
        let (cap, join) = match stroke.is_round {
            true => (Cap::Round, Join::Round),
            false => (Cap::Butt, Join::Miter),
        };
        let mut line = kurbo::Stroke::new(width)
            .with_caps(cap)
            .with_join(join)
            .with_miter_limit(10.0);
        let dashes: &[f64] = match stroke.dash {
            Dash::Solid => &[],
            Dash::Dash => &[6.0, 3.0],
            Dash::Dot => &[1.0, 2.0],
            Dash::DashDot => &[5.0, 3.0, 1.0, 3.0],
            Dash::DashDotDot => &[5.0, 2.0, 1.0, 2.0, 1.0, 2.0],
        };
        let period = dashes.iter().sum::<f64>() * width;
        if !dashes.is_empty() && length(path) <= MOST_DASHES * period {
            line = line.with_caps(Cap::Butt);
            line = line.with_dashes(0.0, dashes.iter().map(|part| part * width));
        }
        self.ctx.set_paint(paint(stroke.color));
        self.ctx.set_stroke(line);
        self.ctx.stroke_path(path);
    }

    /// Контур в единицах `place`.
    fn placed(&mut self, mut path: BezPath, place: Matrix, color: [u8; 3]) {
        path.apply_affine(Affine::scale(self.scale) * affine(place));
        let area = path.control_box();
        let is_near = [area.x0, area.y0, area.x1, area.y1]
            .iter()
            .all(|part| part.abs() <= FAR);
        if is_near {
            let fill = Fill {
                color,
                is_even_odd: false,
            };
            self.path(&path, Some(fill), None);
        }
    }

    fn picture(&mut self, pixels: &Pixels, place: Matrix) {
        let whole = Affine::scale(self.scale) * affine(place);
        let mut path = Rect::new(0.0, 0.0, 1.0, 1.0).to_path(0.1);
        path.apply_affine(whole);
        let area = path.bounding_box();
        let is_near = [area.x0, area.y0, area.x1, area.y1]
            .iter()
            .all(|part| part.abs() <= FAR);
        let Some(source) =
            image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba.clone())
                .filter(|_| is_near)
        else {
            return;
        };
        // Крупный растр сначала уменьшается, иначе точки пропадут.
        let [a, b, c, d, ..] = whole.as_coeffs();
        let shown = |one: f64, two: f64, own: u32| {
            let length = (one.hypot(two) * 1.5).ceil().max(1.0);
            (length as u32).min(own).min(u32::from(u16::MAX))
        };
        let (width, height) = (shown(a, b, pixels.width), shown(c, d, pixels.height));
        let source = match (width, height) == (pixels.width, pixels.height) {
            true => source,
            false => image::imageops::thumbnail(&source, width, height),
        };
        let mut target = Pixmap::new(width as u16, height as u16);
        let points = target.data_as_u8_slice_mut().as_chunks_mut::<4>().0;
        for (point, own) in points.iter_mut().zip(source.pixels()) {
            let [red, green, blue, alpha] = own.0;
            *point = Color32::from_rgba_unmultiplied(red, green, blue, alpha).to_array();
        }
        target.recompute_may_have_transparency();
        self.ctx.set_paint(Image {
            image: ImageSource::Pixmap(Arc::new(target)),
            sampler: ImageSampler {
                quality: ImageQuality::Medium,
                ..ImageSampler::default()
            },
        });
        let cell = Affine::scale_non_uniform(1.0 / f64::from(width), 1.0 / f64::from(height));
        self.ctx.set_paint_transform(whole * cell);
        self.ctx.set_fill_rule(peniko::Fill::NonZero);
        self.ctx.fill_path(&path);
        self.ctx.reset_paint_transform();
    }

    fn finish(mut self) -> Pixmap {
        self.clip(&[]);
        let mut output = Pixmap::new(self.size.0, self.size.1);
        self.ctx.flush();
        self.ctx.render(&mut output, &mut Resources::new());
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_metafile::Item;

    fn square(from: f64, to: f64) -> Vec<Step> {
        vec![
            Step::Move([from, from]),
            Step::Line([to, from]),
            Step::Line([to, to]),
            Step::Line([from, to]),
            Step::Close,
        ]
    }

    #[test]
    fn shapes_and_pictures_stay_inside_clips() {
        let clips = vec![square(0.0, 5.0).into()];
        let fill = Fill {
            color: [200, 0, 0],
            is_even_odd: true,
        };
        let pixels = Pixels {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 200, 255],
        };
        let drawing = Drawing {
            size: (10.0, 10.0),
            items: vec![
                Item {
                    clips,
                    shape: Shape::Path {
                        steps: square(0.0, 10.0),
                        fill: Some(fill),
                        stroke: None,
                    },
                },
                Item {
                    clips: Vec::new(),
                    shape: Shape::Picture {
                        pixels: Arc::new(pixels),
                        place: Matrix([5.0, 0.0, 0.0, 5.0, 5.0, 5.0]),
                    },
                },
            ],
            is_partial: false,
        };
        let image = raster(&drawing, 10).unwrap();
        let at = |x: usize, y: usize| image.pixels()[y * image.width() + x].to_array();
        assert_eq!(at(2, 2), [200, 0, 0, 255]);
        assert_eq!(at(7, 2), [0; 4]);
        assert_eq!(at(7, 7), [0, 0, 200, 255]);
    }
}
