//! Фигуры с контуром, градиентом и тенью.
//!
//! Прямоугольник со сплошной заливкой рисует сама видеокарта. Всё остальное
//! один раз превращается в растр нужного размера и дальше берётся из запаса.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use egui::epaint::{Mesh, PathShape};
use egui::{
    Color32, ColorImage, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions, Vec2,
    emath::Rot2, pos2, vec2,
};
use ro_shapes::{
    Arrow, ArrowKind, Fill, Geometry, Gradient, GradientKind, Line, Look, Outline, Rgba, Segment,
    Shade, Theme,
};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{self, Affine, BezPath, Cap, Join, Point};
use vello_cpu::peniko::{self, Extend, ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, PaintType, Pixmap, RenderContext, RenderSettings, Resources};

use crate::pattern::is_front;
use crate::relief::{Facet, beneath, chisel, halo, rim, soften};
use crate::warp::mirrored;

/// EMU в пункте.
const POINT: f64 = 12_700.0;
/// Больше растр не бывает: дальше он растягивается.
const MAX_SIDE: f64 = 4096.0;
/// Больше штрихов на контуре не различить, а память они занимают.
const MOST_DASHES: f64 = 20_000.0;
/// Сколько точек хранится, прежде чем давно не нужное удаляется.
const BUDGET: usize = 48 << 20;

/// Что нарисовать.
pub struct Figure<'a> {
    pub geometry: &'a Geometry,
    pub look: &'a Look,
    pub theme: &'a Theme,
    /// Размер в пунктах.
    pub size: (f64, f64),
    pub flips: (bool, bool),
    /// Точек экрана в пункте.
    pub scale: f32,
    /// Изображение заливки.
    pub picture: Option<(&'a str, Arc<ColorImage>)>,
}

struct Entry {
    texture: TextureHandle,
    /// Поле вокруг фигуры в точках экрана.
    pad: f32,
    used: u64,
    points: usize,
}

/// Готовые растры одного документа.
#[derive(Default)]
pub struct Vectors {
    entries: HashMap<u64, Entry>,
    turn: u64,
}

impl Vectors {
    /// Рисует фигуру в прямоугольнике `rect`, повёрнутом вокруг середины.
    pub fn paint(
        &mut self,
        painter: &Painter,
        figure: &Figure<'_>,
        rect: Rect,
        angle: f32,
        opacity: f32,
    ) {
        if figure.look.is_empty() || opacity <= 0.0 {
            return;
        }
        if let Some(shape) = figure.simple(rect, angle, opacity) {
            painter.add(shape);
            return;
        }
        let ctx = painter.ctx();
        let pixels = f64::from(ctx.pixels_per_point());
        let side = ctx.input(|input| input.max_texture_side) as f64;
        let mut scale = f64::from(figure.scale) * pixels;
        let pad = figure.pad();
        let largest = figure.size.0.max(figure.size.1) + 2.0 * pad;
        scale = scale.min(side.min(MAX_SIDE) / largest.max(1.0));
        let key = figure.key(scale);
        self.turn += 1;
        let turn = self.turn;
        let entry = self.entries.entry(key).or_insert_with(|| {
            let image = figure.raster(scale, pad);
            let points = image.width() * image.height();
            let name = format!("figure {key:x}");
            Entry {
                texture: ctx.load_texture(name, image, TextureOptions::LINEAR),
                pad: (pad * f64::from(figure.scale)) as f32,
                used: turn,
                points,
            }
        });
        entry.used = turn;
        let mut mesh = Mesh::with_texture(entry.texture.id());
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let tint = Color32::WHITE.gamma_multiply(opacity.min(1.0));
        // Растр округлён до целых точек, поэтому его место считается от угла.
        let size = entry.texture.resolution_vec2() / (scale / f64::from(figure.scale)) as f32;
        let corner = rect.min - Vec2::splat(entry.pad);
        mesh.add_rect_with_uv(Rect::from_min_size(corner, size), whole, tint);
        let turn = Rot2::from_angle(angle);
        if let Some(own) = &figure.look.effects.reflection {
            let place = |point: Pos2| rect.center() + turn * (point - rect.center());
            let drawn = Rect::from_min_size(corner, size);
            let bottom = corners(rect).map(place).map(|at| at.y);
            let (top, bottom) = bottom
                .into_iter()
                .fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
            let gap = (own.distance as f64 / POINT) as f32 * figure.scale;
            painter.add(Shape::mesh(mirrored(
                entry.texture.id(),
                corners(drawn).map(place),
                (bottom, bottom - top, gap),
                &|share| own.opacity(share),
                opacity,
            )));
        }
        mesh.rotate(turn, rect.center());
        painter.add(Shape::mesh(mesh));
        self.tidy();
    }

    /// Освобождает растры, которыми давно не пользовались.
    fn tidy(&mut self) {
        let total: usize = self.entries.values().map(|entry| entry.points).sum();
        if total <= BUDGET {
            return;
        }
        let mut known: Vec<(u64, u64, usize)> = self
            .entries
            .iter()
            .map(|(key, entry)| (entry.used, *key, entry.points))
            .collect();
        known.sort_unstable();
        let mut left = total;
        for (_, key, points) in known {
            if left <= BUDGET / 2 {
                break;
            }
            self.entries.remove(&key);
            left -= points;
        }
    }
}

/// Перекрашивает точку: тёмное становится первым цветом, светлое — вторым.
/// Цвет точки умножен на её непрозрачность.
fn toned([r, g, b, a]: [u8; 4], dark: [u8; 3], light: [u8; 3]) -> [u8; 4] {
    if a == 0 {
        return [0; 4];
    }
    let cover = f32::from(a) / 255.0;
    let gray = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    let share = (gray / f32::from(a)).min(1.0);
    let part = |at: usize| {
        let mixed = f32::from(dark[at]) * (1.0 - share) + f32::from(light[at]) * share;
        (mixed * cover).round() as u8
    };
    [part(0), part(1), part(2), a]
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

fn color(rgba: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

impl Figure<'_> {
    fn key(&self, scale: f64) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.geometry.hash(&mut hasher);
        self.look.hash(&mut hasher);
        (self.theme.colors, self.theme.map, self.flips).hash(&mut hasher);
        // Доли пикселя растр не меняют.
        let pixels = |value: f64| (value * scale * 4.0).round() as i64;
        (pixels(self.size.0), pixels(self.size.1)).hash(&mut hasher);
        ((scale * 1000.0).round() as i64).hash(&mut hasher);
        if let Some((name, image)) = &self.picture {
            (name, image.resolution()).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Фигура, которую видеокарта рисует без растра: прямоугольник или прямая.
    fn simple(&self, rect: Rect, angle: f32, opacity: f32) -> Option<Shape> {
        let Look { fill, line, .. } = self.look;
        if self.look.needs_raster() || line.dash != ro_shapes::Dash::Solid {
            return None;
        }
        let paint = |fill: &Fill| match fill {
            Fill::None => Some(Color32::TRANSPARENT),
            Fill::Solid(own) => Some(color(own.resolve(self.theme)).gamma_multiply(opacity)),
            _ => None,
        };
        let width = ((line.width as f64 / POINT) as f32 * self.scale).max(0.5);
        let stroke = match line.is_none() {
            true => Stroke::NONE,
            false => Stroke::new(width, paint(&line.fill)?),
        };
        let turn = Rot2::from_angle(angle);
        let place = |point: Pos2| rect.center() + turn * (point - rect.center());
        let name = self.geometry.name()?;
        if name == "rect" {
            let corners = corners(rect).map(place).to_vec();
            return Some(PathShape::convex_polygon(corners, paint(fill)?, stroke).into());
        }
        let is_plain = matches!(name, "line" | "straightConnector1" | "lineInv")
            && line.head.is_none()
            && line.tail.is_none();
        if !is_plain {
            return None;
        }
        let rises = (self.flips.0 != self.flips.1) != (name == "lineInv");
        let ends = match rises {
            true => [rect.left_bottom(), rect.right_top()],
            false => [rect.left_top(), rect.right_bottom()],
        };
        Some(Shape::line_segment(ends.map(place), stroke))
    }

    /// Поле вокруг фигуры в пунктах: линия, наконечники и тень.
    fn pad(&self) -> f64 {
        let line = &self.look.line;
        let width = match line.is_none() {
            true => 0.0,
            false => line.width as f64 / POINT,
        };
        let arrows = [line.head, line.tail].into_iter().flatten();
        let arrow = arrows
            .map(|arrow| arrow_size(arrow, width).0)
            .fold(0.0, f64::max);
        let effects = &self.look.effects;
        let glow = effects.glow.as_ref().map_or(0, |glow| glow.radius);
        let rim = self.look.solid.as_ref().map_or(0, |solid| solid.contour);
        let around = glow.max(rim) as f64 / POINT;
        let shadow = effects.shadow.as_ref().map_or(0.0, |shadow| {
            let grown = f64::from(shadow.scale.0.max(shadow.scale.1) - 100_000).max(0.0);
            let grown = grown / 100_000.0 * self.size.0.max(self.size.1) / 2.0;
            (shadow.blur + shadow.distance) as f64 / POINT + grown
        });
        // Острый угол линии выступает дальше половины её толщины.
        let reach = self.reach();
        (width * 2.0).max(arrow) + shadow.max(around) + reach + 1.0
    }

    /// Насколько контур выходит за рамку: выноски делают это всегда.
    fn reach(&self) -> f64 {
        let outline = self.geometry.outline(self.size.0, self.size.1);
        let mut reach = 0.0_f64;
        let mut add = |x: f64, y: f64| {
            let out = [-x, -y, x - self.size.0, y - self.size.1];
            reach = out.into_iter().fold(reach, f64::max);
        };
        for segment in outline.figures.iter().flat_map(|figure| &figure.segments) {
            match segment {
                Segment::Move(x, y) | Segment::Line(x, y) => add(*x, *y),
                Segment::Cubic([ax, ay, bx, by, x, y]) => {
                    add(*ax, *ay);
                    add(*bx, *by);
                    add(*x, *y);
                }
                Segment::Close => {}
            }
        }
        // Выноска может стоять далеко, но растр в десятки фигур не нужен.
        reach.min(self.size.0.max(self.size.1) * 3.0)
    }

    fn raster(&self, scale: f64, pad: f64) -> ColorImage {
        let side = |value: f64| match ((value + 2.0 * pad) * scale).ceil() {
            side if side.is_finite() => side.clamp(1.0, MAX_SIDE) as u16,
            _ => MAX_SIDE as u16,
        };
        let (width, height) = (side(self.size.0), side(self.size.1));
        let outline = self.geometry.outline(self.size.0, self.size.1);
        let flip = |on: bool| if on { -1.0 } else { 1.0 };
        let (x, y) = (self.size.0 / 2.0, self.size.1 / 2.0);
        // Пункты фигуры: отражение вокруг середины, поле и масштаб экрана.
        let place = Affine::scale(scale)
            * Affine::translate((pad + x, pad + y))
            * Affine::scale_non_uniform(flip(self.flips.0), flip(self.flips.1))
            * Affine::translate((-x, -y));
        let mut pixels = self.draw(&outline, place, (width, height), None);
        let silhouette = self.look.needs_raster().then(|| {
            let shape = self.draw(&outline, place, (width, height), Some(()));
            let points = shape.as_chunks::<4>().0.iter();
            points.map(|pixel| pixel[3]).collect::<Vec<u8>>()
        });
        let silhouette = silhouette.unwrap_or_default();
        self.shape_edge(&mut pixels, &silhouette, (width, height), scale);
        if let Some(shadow) = &self.look.effects.shadow {
            let [r, g, b, alpha] = shadow.color.resolve(self.theme);
            let grown = (
                f64::from(shadow.scale.0) / 100_000.0,
                f64::from(shadow.scale.1) / 100_000.0,
            );
            let angle = f64::from(shadow.angle) / 60_000.0;
            let distance = shadow.distance as f64 / POINT * scale;
            let (sin, cos) = angle.to_radians().sin_cos();
            let shift = (distance * cos, distance * sin);
            let mut mask = moved(&silhouette, (width, height), shift, grown);
            blur(
                &mut mask,
                (width, height),
                shadow.blur as f64 / POINT * scale / 2.0,
            );
            beneath(&mut pixels, &mask, [r, g, b, alpha]);
        }
        let points = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| Color32::from_rgba_premultiplied(pixel[0], pixel[1], pixel[2], pixel[3]))
            .collect();
        ColorImage::new([usize::from(width), usize::from(height)], points)
    }

    /// Скос, обводка, мягкий край и свечение: всё, что идёт вдоль контура.
    fn shape_edge(&self, pixels: &mut [u8], mask: &[u8], size: (u16, u16), scale: f64) {
        let length = |emu: i64| (emu as f64 / POINT * scale) as f32;
        let effects = &self.look.effects;
        if let Some(solid) = &self.look.solid {
            if let Some(bevel) = &solid.top {
                let (x, y) = solid.light.direction();
                let facet = Facet {
                    preset: &bevel.preset,
                    width: length(bevel.width),
                    height: length(bevel.height),
                    light: (x as f32, y as f32),
                };
                chisel(pixels, mask, size, &facet);
            }
            if solid.contour > 0 {
                let color = solid.contour_color.as_ref();
                let color = color.map_or([0, 0, 0, 255], |own| own.resolve(self.theme));
                beneath(pixels, &rim(mask, size, length(solid.contour)), color);
            }
        }
        if effects.soft_edge > 0 {
            soften(pixels, mask, size, length(effects.soft_edge));
        }
        if let Some(glow) = &effects.glow {
            let color = glow.color.resolve(self.theme);
            beneath(pixels, &halo(mask, size, length(glow.radius)), color);
        }
    }

    /// Точки фигуры с умноженной прозрачностью. `mask` — чёрный силуэт.
    fn draw(
        &self,
        outline: &Outline,
        place: Affine,
        (width, height): (u16, u16),
        mask: Option<()>,
    ) -> Vec<u8> {
        let settings = RenderSettings {
            num_threads: 0,
            ..RenderSettings::default()
        };
        let mut ctx = RenderContext::new_with(width, height, settings);
        ctx.set_transform(place);
        ctx.set_fill_rule(peniko::Fill::EvenOdd);
        let solid = || PaintType::from(AlphaColor::<Srgb>::BLACK);
        let line = &self.look.line;
        for figure in &outline.figures {
            let path = path(&figure.segments);
            if figure.shade != Shade::None && !self.look.fill.is_none() {
                match mask {
                    Some(()) => ctx.set_paint(solid()),
                    None => self.set_paint(&mut ctx, &self.look.fill, figure.shade),
                }
                ctx.fill_path(&path);
                ctx.reset_paint_transform();
            }
            if figure.is_stroked && !line.is_none() {
                match mask {
                    Some(()) => ctx.set_paint(solid()),
                    None => self.set_paint(&mut ctx, &line.fill, Shade::Normal),
                }
                self.stroke(&mut ctx, path, line);
                ctx.reset_paint_transform();
            }
        }
        let mut output = Pixmap::new(width, height);
        let mut resources = Resources::new();
        ctx.flush();
        ctx.render(&mut output, &mut resources);
        output.data_as_u8_slice().to_vec()
    }

    fn stroke(&self, ctx: &mut RenderContext, mut path: BezPath, line: &Line) {
        let width = (line.width as f64 / POINT).max(0.25);
        let is_open = !path
            .elements()
            .iter()
            .any(|part| matches!(part, kurbo::PathEl::ClosePath));
        let mut heads = Vec::new();
        if is_open {
            for (arrow, is_end) in [(line.head, false), (line.tail, true)] {
                if let Some(arrow) = arrow {
                    heads.extend(cut(&mut path, arrow, width, is_end));
                }
            }
        }
        let cap = if line.is_round { Cap::Round } else { Cap::Butt };
        let mut stroke = kurbo::Stroke::new(width)
            .with_caps(cap)
            .with_join(Join::Miter)
            .with_miter_limit(8.0);
        let dashes = line.dash.pattern().iter().map(|part| part * width);
        let dashes: Vec<f64> = dashes.collect();
        if !dashes.is_empty() && length(&path) <= MOST_DASHES * dashes.iter().sum::<f64>() {
            stroke = stroke.with_dashes(0.0, dashes);
        }
        ctx.set_stroke(stroke);
        ctx.stroke_path(&path);
        for (head, is_filled) in heads {
            if is_filled {
                ctx.fill_path(&head);
            } else {
                ctx.set_stroke(kurbo::Stroke::new(width).with_caps(Cap::Round));
                ctx.stroke_path(&head);
            }
        }
    }

    fn set_paint(&self, ctx: &mut RenderContext, fill: &Fill, shade: Shade) {
        let paint = |rgba: Rgba| {
            let [r, g, b, a] = shaded(rgba, shade);
            AlphaColor::<Srgb>::from_rgba8(r, g, b, a)
        };
        match fill {
            Fill::None => ctx.set_paint(AlphaColor::<Srgb>::TRANSPARENT),
            Fill::Solid(own) => ctx.set_paint(paint(own.resolve(self.theme))),
            Fill::Gradient(gradient) => {
                let (brush, transform) = self.gradient(gradient, &paint);
                ctx.set_paint(brush);
                ctx.set_paint_transform(transform);
            }
            Fill::Pattern { name, front, back } => {
                let (front, back) = (front.resolve(self.theme), back.resolve(self.theme));
                let mut cell = Pixmap::new(8, 8);
                for y in 0..8_u16 {
                    for x in 0..8_u16 {
                        let is_front = is_front(name, usize::from(x), usize::from(y));
                        let own = paint(if is_front { front } else { back });
                        cell.set_pixel(x, y, own.premultiply().to_rgba8());
                    }
                }
                cell.recompute_may_have_transparency();
                ctx.set_paint(image(cell, true, 1.0));
                // Точка узора — три четверти пункта, как на экране 96 точек.
                ctx.set_paint_transform(Affine::scale(0.75));
            }
            Fill::Picture {
                crop,
                is_tiled,
                tone,
                ..
            } => {
                let Some((_, picture)) = &self.picture else {
                    ctx.set_paint(paint([0xE8, 0xE8, 0xE8, 255]));
                    return;
                };
                let [across, down] = picture.resolution();
                let mut pixels = Pixmap::new(across as u16, down as u16);
                let colors = tone.duotone.as_ref();
                let colors = colors.map(|pair| pair.each_ref().map(|own| own.opaque(self.theme)));
                let points = pixels.data_as_u8_slice_mut().as_chunks_mut::<4>().0;
                let table =
                    (tone.correction != Default::default()).then(|| tone.correction.channels());
                for (point, own) in points.iter_mut().zip(picture.pixels()) {
                    let own = table
                        .as_ref()
                        .map_or(*own, |t| crate::picture::adjust(*own, t));
                    *point = match &colors {
                        Some([dark, light]) => toned(own.to_array(), *dark, *light),
                        None => own.to_array(),
                    };
                }
                pixels.recompute_may_have_transparency();
                let opacity = tone.opacity as f32 / 100_000.0;
                ctx.set_paint(image(pixels, *is_tiled, opacity));
                let part = |side: i32| f64::from(side) / 100_000.0;
                let shown = (
                    (1.0 - part(crop.left) - part(crop.right)).max(0.001),
                    (1.0 - part(crop.top) - part(crop.bottom)).max(0.001),
                );
                let (width, height) = (across as f64, down as f64);
                ctx.set_paint_transform(match is_tiled {
                    true => Affine::scale(0.75),
                    false => {
                        Affine::scale_non_uniform(
                            self.size.0 / (width * shown.0),
                            self.size.1 / (height * shown.1),
                        ) * Affine::translate((-part(crop.left) * width, -part(crop.top) * height))
                    }
                });
            }
        }
    }

    fn gradient(
        &self,
        gradient: &Gradient,
        paint: &dyn Fn(Rgba) -> AlphaColor<Srgb>,
    ) -> (peniko::Gradient, Affine) {
        let (width, height) = (self.size.0.max(0.01), self.size.1.max(0.01));
        let stops: Vec<(f32, AlphaColor<Srgb>)> = gradient
            .stops
            .iter()
            .map(|stop| {
                let color = paint(stop.color.resolve(self.theme));
                (stop.at as f32 / 100_000.0, color)
            })
            .collect();
        let middle = Point::new(width / 2.0, height / 2.0);
        match gradient.kind {
            GradientKind::Linear { angle, scaled } => {
                let mut angle = (f64::from(angle) / 60_000.0).to_radians();
                if scaled {
                    angle = (angle.sin() * height).atan2(angle.cos() * width);
                }
                let (sin, cos) = angle.sin_cos();
                // Ось проходит через середину и касается дальних углов.
                let half = (width * cos.abs() + height * sin.abs()) / 2.0;
                let start = Point::new(middle.x - cos * half, middle.y - sin * half);
                let end = Point::new(middle.x + cos * half, middle.y + sin * half);
                let brush = peniko::Gradient::new_linear(start, end);
                (brush.with_stops(stops.as_slice()), Affine::IDENTITY)
            }
            GradientKind::Circle { focus }
            | GradientKind::Rectangle { focus }
            | GradientKind::Shape { focus } => {
                let part = |side: i32| f64::from(side) / 100_000.0;
                let x = (part(focus[0]) + 1.0 - part(focus[2])) / 2.0 * width;
                let y = (part(focus[1]) + 1.0 - part(focus[3])) / 2.0 * height;
                // Круг доходит до самого дальнего угла и растянут по рамке.
                let far = (x.max(width - x), y.max(height - y));
                let reach = std::f64::consts::SQRT_2;
                let brush = peniko::Gradient::new_radial(Point::ZERO, 1.0);
                let place = Affine::translate((x, y))
                    * Affine::scale_non_uniform(far.0 * reach, far.1 * reach);
                (brush.with_stops(stops.as_slice()), place)
            }
        }
    }
}

fn image(pixels: Pixmap, is_tiled: bool, opacity: f32) -> Image {
    let extend = if is_tiled {
        Extend::Repeat
    } else {
        Extend::Pad
    };
    Image {
        image: ImageSource::Pixmap(Arc::new(pixels)),
        sampler: ImageSampler {
            x_extend: extend,
            y_extend: extend,
            quality: match is_tiled {
                true => ImageQuality::Low,
                false => ImageQuality::Medium,
            },
            alpha: opacity,
        },
    }
}

/// Грани объёмных фигур светлее или темнее основной заливки.
fn shaded([r, g, b, a]: Rgba, shade: Shade) -> Rgba {
    let mix = |to: f32, share: f32| {
        [r, g, b].map(|part| (f32::from(part) * (1.0 - share) + to * share).round() as u8)
    };
    let [r, g, b] = match shade {
        Shade::Normal | Shade::None => [r, g, b],
        Shade::Lighten => mix(255.0, 0.4),
        Shade::LightenLess => mix(255.0, 0.2),
        Shade::Darken => mix(0.0, 0.4),
        Shade::DarkenLess => mix(0.0, 0.2),
    };
    [r, g, b, a]
}

fn path(segments: &[Segment]) -> BezPath {
    let mut path = BezPath::new();
    for segment in segments {
        match *segment {
            Segment::Move(x, y) => path.move_to((x, y)),
            // Повреждённый контур может начаться без первой точки.
            _ if path.elements().is_empty() => path.move_to((0.0, 0.0)),
            Segment::Line(x, y) => path.line_to((x, y)),
            Segment::Cubic([ax, ay, bx, by, x, y]) => path.curve_to((ax, ay), (bx, by), (x, y)),
            Segment::Close => path.close_path(),
        }
    }
    path
}

/// Длина и ширина наконечника в пунктах. У тонкой линии он не мельче, чем у
/// двухпунктовой.
fn arrow_size(arrow: Arrow, width: f64) -> (f64, f64) {
    let part = |size: u8| [2.0, 3.0, 5.0][usize::from(size.min(2))] * width.max(2.0);
    (part(arrow.length), part(arrow.width))
}

/// Длина контура сверху: у кривой берётся её управляющая ломаная.
pub(crate) fn length(path: &BezPath) -> f64 {
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    let mut total = 0.0;
    for part in path.elements() {
        let points: &[Point] = match part {
            kurbo::PathEl::MoveTo(at) => {
                (start, last) = (*at, *at);
                &[]
            }
            kurbo::PathEl::LineTo(at) => &[*at],
            kurbo::PathEl::QuadTo(a, at) => &[*a, *at],
            kurbo::PathEl::CurveTo(a, b, at) => &[*a, *b, *at],
            kurbo::PathEl::ClosePath => &[start],
        };
        for point in points {
            total += last.distance(*point);
            last = *point;
        }
    }
    total
}

/// Укорачивает линию и возвращает наконечник. Второе значение — заливается ли
/// он.
fn cut(path: &mut BezPath, arrow: Arrow, width: f64, is_end: bool) -> Option<(BezPath, bool)> {
    let mut parts: Vec<kurbo::PathEl> = path.elements().to_vec();
    let ends = |parts: &[kurbo::PathEl]| -> Option<(Point, Point)> {
        use kurbo::PathEl::{CurveTo, LineTo, MoveTo, QuadTo};
        let point = |part: &kurbo::PathEl| match part {
            MoveTo(p) | LineTo(p) | QuadTo(_, p) | CurveTo(_, _, p) => Some(*p),
            kurbo::PathEl::ClosePath => None,
        };
        if is_end {
            let last = parts.last()?;
            let before = match last {
                CurveTo(_, b, _) => *b,
                QuadTo(b, _) => *b,
                _ => point(parts.get(parts.len().checked_sub(2)?)?)?,
            };
            Some((point(last)?, before))
        } else {
            let after = match parts.get(1)? {
                CurveTo(a, ..) | QuadTo(a, _) => *a,
                other => point(other)?,
            };
            Some((point(parts.first()?)?, after))
        }
    };
    let (tip, near) = ends(&parts)?;
    let back = near - tip;
    let length = back.hypot();
    if length == 0.0 {
        return None;
    }
    let (long, wide) = arrow_size(arrow, width);
    let back = back / length;
    let side = kurbo::Vec2::new(-back.y, back.x) * (wide / 2.0);
    let base = tip + back * long;
    let mut head = BezPath::new();
    let (shift, is_filled) = match arrow.kind {
        ArrowKind::Triangle => {
            head.move_to(tip);
            head.line_to(base + side);
            head.line_to(base - side);
            head.close_path();
            (long * 0.9, true)
        }
        ArrowKind::Stealth => {
            head.move_to(tip);
            head.line_to(base + side);
            head.line_to(tip + back * (long * 0.6));
            head.line_to(base - side);
            head.close_path();
            (long * 0.55, true)
        }
        ArrowKind::Diamond => {
            let half = back * (long / 2.0);
            head.move_to(tip - half);
            head.line_to(tip + side);
            head.line_to(tip + half);
            head.line_to(tip - side);
            head.close_path();
            (0.0, true)
        }
        ArrowKind::Oval => {
            let angle = back.y.atan2(back.x);
            let oval = kurbo::Ellipse::new(tip, (long / 2.0, wide / 2.0), angle);
            head.extend(kurbo::Shape::path_elements(&oval, 0.01));
            (0.0, true)
        }
        ArrowKind::Open => {
            head.move_to(base + side);
            head.line_to(tip);
            head.line_to(base - side);
            (width * 0.5, false)
        }
    };
    let moved = tip + back * shift.min(length * 0.95);
    let at = if is_end { parts.len() - 1 } else { 0 };
    match &mut parts[at] {
        kurbo::PathEl::MoveTo(p)
        | kurbo::PathEl::LineTo(p)
        | kurbo::PathEl::QuadTo(_, p)
        | kurbo::PathEl::CurveTo(_, _, p) => *p = moved,
        kurbo::PathEl::ClosePath => {}
    }
    *path = BezPath::from_vec(parts);
    Some((head, is_filled))
}

/// Силуэт на новом месте и в новом размере. Размер меняется от середины.
fn moved(
    mask: &[u8],
    (width, height): (u16, u16),
    (dx, dy): (f64, f64),
    (sx, sy): (f64, f64),
) -> Vec<u8> {
    let (width, height) = (i64::from(width), i64::from(height));
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let mut output = vec![0; mask.len()];
    if sx <= 0.0 || sy <= 0.0 {
        return output;
    }
    for y in 0..height {
        let from_y = ((y as f64 + 0.5 - cy - dy) / sy + cy).floor() as i64;
        if !(0..height).contains(&from_y) {
            continue;
        }
        for x in 0..width {
            let from_x = ((x as f64 + 0.5 - cx - dx) / sx + cx).floor() as i64;
            if (0..width).contains(&from_x) {
                output[(y * width + x) as usize] = mask[(from_y * width + from_x) as usize];
            }
        }
    }
    output
}

/// Размытие тремя проходами среднего: на глаз неотличимо от гауссова.
fn blur(mask: &mut [u8], (width, height): (u16, u16), sigma: f64) {
    let radius = (sigma * 1.0).round() as usize;
    if radius == 0 {
        return;
    }
    let (width, height) = (usize::from(width), usize::from(height));
    let mut line = vec![0_u8; width.max(height)];
    let mut pass = |mask: &mut [u8], start: usize, step: usize, count: usize| {
        for (at, slot) in line.iter_mut().enumerate().take(count) {
            *slot = mask[start + at * step];
        }
        let size = (2 * radius + 1) as u32;
        let mut sum: u32 = line[..count.min(radius + 1)]
            .iter()
            .map(|v| u32::from(*v))
            .sum();
        for at in 0..count {
            mask[start + at * step] = ((sum + size / 2) / size) as u8;
            if at + radius + 1 < count {
                sum += u32::from(line[at + radius + 1]);
            }
            if at >= radius {
                sum -= u32::from(line[at - radius]);
            }
        }
    };
    for _ in 0..3 {
        for y in 0..height {
            pass(mask, y * width, 1, width);
        }
        for x in 0..width {
            pass(mask, x, width, height);
        }
    }
}

/// Прямоугольник с текстурой, повёрнутый вокруг середины. `part` — видимая
/// часть изображения в долях.
pub fn paint_picture(
    painter: &Painter,
    texture: &TextureHandle,
    (rect, part): (Rect, Rect),
    angle: f32,
    flips: (bool, bool),
    opacity: f32,
) {
    // Отрицательная обрезка — поле вокруг изображения.
    let shown = part.intersect(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
    if !shown.is_positive() || !part.is_positive() {
        return;
    }
    let size = rect.size() / part.size();
    let place = Rect::from_min_size(
        rect.min + (shown.min - part.min) * size,
        shown.size() * size,
    );
    let center = rect.center();
    let mirror = vec2(
        if flips.0 { -1.0 } else { 1.0 },
        if flips.1 { -1.0 } else { 1.0 },
    );
    let turn = Rot2::from_angle(angle);
    let tint = Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0));
    let mut mesh = Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(place, shown, tint);
    for vertex in &mut mesh.vertices {
        vertex.pos = center + turn * ((vertex.pos - center) * mirror);
    }
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_shapes::{Color, Dash, Effects, Shadow, Stop};

    fn raster(geometry: &str, look: &Look, size: (f64, f64)) -> (ColorImage, usize) {
        let geometry = Geometry::preset(geometry);
        let theme = Theme::default();
        let figure = Figure {
            geometry: &geometry,
            look,
            theme: &theme,
            size,
            flips: (false, false),
            scale: 1.0,
            picture: None,
        };
        let pad = figure.pad();
        let image = figure.raster(1.0, pad);
        (image, pad.round() as usize)
    }

    fn at((image, pad): &(ColorImage, usize), x: usize, y: usize) -> [u8; 4] {
        let point = image.pixels()[(y + pad) * image.width() + x + pad];
        point.to_array()
    }

    fn solid(color: [u8; 3]) -> Look {
        Look {
            fill: Fill::Solid(Color::rgb(color)),
            ..Look::default()
        }
    }

    #[test]
    fn concave_shapes_and_holes_are_filled_exactly() {
        let red = [200, 0, 0];
        let frame = raster("frame", &solid(red), (80.0, 80.0));
        assert_eq!(at(&frame, 4, 40), [200, 0, 0, 255]);
        assert_eq!(at(&frame, 40, 40), [0, 0, 0, 0]);
        let star = raster("star5", &solid(red), (100.0, 100.0));
        assert_eq!(at(&star, 50, 50), [200, 0, 0, 255]);
        // Между лучами пусто.
        assert_eq!(at(&star, 20, 10), [0, 0, 0, 0]);
    }

    #[test]
    fn endless_dashes_become_a_solid_line() {
        let look = Look {
            line: Line {
                dash: Dash::Dot,
                ..Line::solid(Color::rgb([200, 0, 0]), 1)
            },
            ..Look::default()
        };
        // Наибольшая рамка формата: триллионы штрихов.
        let started = std::time::Instant::now();
        let (image, _) = raster("rect", &look, (2.0e9, 2.0e9));
        assert!(image.width() <= MAX_SIDE as usize);
        assert!(started.elapsed().as_secs() < 20);
        // Нулевой растр видеокарта не принимает.
        let (image, _) = raster("rect", &look, (f64::INFINITY, f64::NAN));
        assert!(image.width() > 0 && image.height() > 0);
    }

    #[test]
    fn gradient_goes_along_its_axis() {
        let stop = |at, part| Stop {
            at,
            color: Color::rgb([part; 3]),
        };
        let look = Look {
            fill: Fill::Gradient(Gradient {
                kind: GradientKind::Linear {
                    angle: 0,
                    scaled: false,
                },
                stops: vec![stop(0, 0), stop(100_000, 250)],
                turns: true,
            }),
            ..Look::default()
        };
        let shape = raster("ellipse", &look, (100.0, 60.0));
        let (left, middle, right) = (at(&shape, 5, 30), at(&shape, 50, 30), at(&shape, 95, 30));
        assert!(left[0] < 30 && right[0] > 220, "{left:?} {right:?}");
        assert!(middle[0].abs_diff(125) < 6, "{middle:?}");
        assert_eq!(at(&shape, 50, 5)[0].abs_diff(middle[0]) / 4, 0);
    }

    #[test]
    fn shadow_is_soft_and_shifted() {
        let look = Look {
            effects: Effects {
                shadow: Some(Shadow {
                    color: Color::rgb([0, 0, 0]),
                    blur: 8 * 12_700,
                    distance: 10 * 12_700,
                    angle: 0,
                    scale: (100_000, 100_000),
                }),
                ..Effects::default()
            },
            ..solid([0, 0, 255])
        };
        let shape = raster("rect", &look, (60.0, 60.0));
        assert_eq!(at(&shape, 30, 30), [0, 0, 255, 255]);
        let (near, far) = (at(&shape, 63, 30)[3], at(&shape, 74, 30)[3]);
        assert!(near > 180 && (10..150).contains(&far), "{near} {far}");
    }

    #[test]
    fn dashes_leave_gaps_and_arrow_is_wider_than_the_line() {
        let line = Line {
            dash: Dash::SystemDash,
            tail: Some(Arrow::new(ArrowKind::Triangle)),
            ..Line::solid([0, 0, 0], 4 * 12_700)
        };
        let look = Look {
            line,
            ..Look::default()
        };
        let shape = raster("straightConnector1", &look, (100.0, 0.0));
        let inks: Vec<bool> = (0..80).map(|x| at(&shape, x, 0)[3] > 128).collect();
        assert!(inks.contains(&true) && inks.contains(&false), "{inks:?}");
        assert_eq!(at(&shape, 90, 3)[3], 255);
    }
}
