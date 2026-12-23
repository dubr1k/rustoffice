//! Показ фигур и надписей листа и документа. Цвета берутся из файла и не
//! зависят от темы окна.

use std::sync::Arc;

use egui::emath::Rot2;
use egui::epaint::TextShape;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, ColorImage, Context, FontId, Galley, Painter, Pos2, Rect, Stroke};
use egui::{Vec2, vec2};
use ro_figures::{Anchor, Art, BREAK, Body, EMU, Figure, Flow, Frame, Part, Side, Style, TURN};
use ro_shapes::{Fill, Theme};

use crate::vector::{Figure as Drawing, Vectors};
use crate::{Fonts, rgb};

/// Без переноса строка может быть сколь угодно длинной.
const FREE: f32 = 100_000.0;

/// Чем рисовать фигуры одного документа.
pub struct FigureBrush<'a> {
    pub painter: &'a Painter,
    pub fonts: &'a mut Fonts,
    pub vectors: &'a mut Vectors,
    pub theme: &'a Theme,
    /// Изображение заливки по имени из модели.
    pub image: &'a dyn Fn(&str) -> Option<Arc<ColorImage>>,
    /// Точек экрана в пункте.
    pub scale: f32,
}

/// Рамка до поворота. На листе и в тексте место стоящей на боку фигуры
/// записано уже повёрнутым.
fn upright(rect: Rect, is_sideways: bool) -> Rect {
    match is_sideways {
        true => Rect::from_center_size(rect.center(), vec2(rect.height(), rect.width())),
        false => rect,
    }
}

fn angle(rotation: i64) -> f32 {
    (rotation.rem_euclid(TURN) as f64 / TURN as f64 * std::f64::consts::TAU) as f32
}

impl FigureBrush<'_> {
    /// `rect` — место объекта на экране.
    pub fn paint(&mut self, art: &Art, rect: Rect) {
        match art {
            Art::Figure(figure) => self.figure(figure, upright(rect, figure.is_sideways())),
            Art::Group(parts) => self.parts(parts, rect),
            Art::Diagram(own) => {
                let size = rect.size() / self.scale.max(f32::MIN_POSITIVE);
                let size = (f64::from(size.x), f64::from(size.y));
                self.parts(&own.parts(size), rect);
            }
        }
    }

    fn parts(&mut self, parts: &[Part], rect: Rect) {
        for part in parts {
            self.figure(&part.figure, inside(rect, &part.frame));
        }
    }

    /// `rect` — рамка фигуры до поворота.
    fn figure(&mut self, figure: &Figure, rect: Rect) {
        if !rect.is_finite() || self.scale <= 0.0 {
            return;
        }
        let near = rect.expand(rect.size().max_elem() + 64.0);
        if !near.intersects(self.painter.clip_rect()) {
            return;
        }
        let size = rect.size() / self.scale;
        let size = (f64::from(size.x), f64::from(size.y));
        let picture = match &figure.look.fill {
            Fill::Picture { resource, .. } => {
                (self.image)(resource).map(|image| (resource.as_str(), image))
            }
            _ => None,
        };
        let drawing = Drawing {
            geometry: &figure.geometry,
            look: &figure.look,
            theme: self.theme,
            size,
            flips: figure.flips,
            scale: self.scale,
            picture,
        };
        let turn = angle(figure.rotation);
        self.vectors.paint(self.painter, &drawing, rect, turn, 1.0);
        if let Some(body) = figure.body.as_ref().filter(|body| !body.text().is_empty()) {
            self.body(figure, body, rect);
        }
    }

    fn body(&mut self, figure: &Figure, body: &Body, rect: Rect) {
        let mut area = rect;
        if !figure.geometry.is_rectangle() {
            let size = rect.size() / self.scale;
            let outline = figure
                .geometry
                .outline(f64::from(size.x), f64::from(size.y));
            let [left, top, right, bottom] = outline.text.map(|side| side as f32 * self.scale);
            area = Rect::from_min_max(rect.min + vec2(left, top), rect.min + vec2(right, bottom));
        }
        let turn = |angle: f32, center: Pos2, point: Pos2| {
            center + Rot2::from_angle(angle) * (point - center)
        };
        let whole = angle(figure.rotation);
        let middle = turn(whole, rect.center(), area.center());
        // Отражённая сверху вниз фигура показывает текст вверх ногами.
        let mut own = whole
            + if figure.flips.1 {
                std::f32::consts::PI
            } else {
                0.0
            };
        let mut size = area.size();
        if body.flow != Flow::Horizontal {
            let quarter = std::f32::consts::FRAC_PI_2;
            own += if body.flow == Flow::Down {
                quarter
            } else {
                -quarter
            };
            size = vec2(size.y, size.x);
        }
        let area = Rect::from_center_size(middle, size);
        let scale = self.scale;
        for (galley, corner) in lay_out(
            self.painter.ctx(),
            self.fonts,
            self.theme,
            body,
            size,
            scale,
        ) {
            let at = turn(own, middle, area.min + corner);
            let text = TextShape::new(at, galley, Color32::BLACK).with_angle(own);
            self.painter.add(text);
        }
    }
}

fn inside(rect: Rect, frame: &Frame) -> Rect {
    let min = rect.min + vec2(frame.x as f32, frame.y as f32) * rect.size();
    let size = vec2(frame.width as f32, frame.height as f32) * rect.size();
    Rect::from_min_size(min, size)
}

/// Абзацы и их места от угла области размером `size` точек экрана.
fn lay_out(
    ctx: &Context,
    fonts: &mut Fonts,
    theme: &Theme,
    body: &Body,
    size: Vec2,
    scale: f32,
) -> Vec<(Arc<Galley>, Vec2)> {
    let inset = |value: i64| (value as f64 / EMU) as f32 * scale;
    let [left, top, right, bottom] = body.insets.map(inset);
    let width = (size.x - left - right).max(1.0);
    let mut lines = Vec::with_capacity(body.paragraphs.len());
    let mut y = 0.0;
    for paragraph in &body.paragraphs {
        let mut job = LayoutJob {
            wrap: TextWrapping {
                max_width: if body.wraps { width } else { FREE },
                ..TextWrapping::default()
            },
            keep_trailing_whitespace: true,
            round_output_to_gui: false,
            ..LayoutJob::default()
        };
        let x = match paragraph.side {
            Side::Center => {
                job.halign = Align::Center;
                left + width / 2.0
            }
            Side::End => {
                job.halign = Align::Max;
                left + width
            }
            Side::Justify => {
                job.justify = true;
                left
            }
            Side::Start => left,
        };
        for run in &paragraph.runs {
            let text = run.text.replace(BREAK, "\n");
            job.append(&text, 0.0, glyphs(ctx, fonts, theme, &run.style, scale));
        }
        if job.text.is_empty() {
            job.sections.clear();
            job.append("", 0.0, glyphs(ctx, fonts, theme, &paragraph.mark, scale));
        }
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let height = galley.size().y;
        lines.push((galley, vec2(x, y)));
        y += height;
    }
    let free = size.y - top - bottom - y;
    let shift = top
        + match body.anchor {
            Anchor::Top => 0.0,
            Anchor::Middle => free / 2.0,
            Anchor::Bottom => free,
        };
    for (_, corner) in &mut lines {
        corner.y += shift;
    }
    lines
}

fn glyphs(
    ctx: &Context,
    fonts: &mut Fonts,
    theme: &Theme,
    style: &Style,
    scale: f32,
) -> TextFormat {
    let size = (style.size as f32 / 100.0 * scale).max(1.0);
    let name = style.font.as_deref().unwrap_or("+mn-lt");
    let name = theme.font(name).or(Some("sans-serif"));
    let face = fonts.face(ctx, name, style.bold, style.italic);
    let color = style.color.as_ref();
    let color = color.map_or(Color32::BLACK, |color| rgb(color.opaque(theme)));
    let line = Stroke::new((size / 14.0).max(1.0), color);
    let drawn = |is_on: bool| if is_on { line } else { Stroke::NONE };
    TextFormat {
        italics: face.slant,
        coords: face.coords,
        underline: drawn(style.underline),
        strikethrough: drawn(style.strike),
        ..TextFormat::simple(FontId::new(size, face.family), color)
    }
}
