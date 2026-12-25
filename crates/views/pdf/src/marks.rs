//! Новые пометки поверх изображения страницы. Записанные в файл рисует
//! отрисовщик PDF.

use egui::epaint::text::{FontData, FontInsert, FontPriority, InsertFontFamily};
use egui::epaint::{CubicBezierShape, PathShape, TextShape};
use egui::{
    Color32, Context, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
    vec2,
};
use ro_pdf::{Annotation, AnnotationKind, Body, Frame, Ink, Lines, Point, TextBox, curve};
use ro_view_kit::{Icon, paint_icon, rgb};

/// Имя, под которым egui знает шрифт надписей.
const FAMILY: &str = "pdf text box";

/// Место страницы на экране.
#[derive(Clone, Copy)]
pub(crate) struct Sheet {
    pub area: Rect,
    pub scale: f32,
}

impl Sheet {
    pub fn point(&self, point: Point) -> Pos2 {
        self.area.min + vec2(point.x, point.y) * self.scale
    }

    pub fn rect(&self, rect: &ro_pdf::Rect) -> Rect {
        let corner = self.point(Point {
            x: rect.x,
            y: rect.y,
        });
        Rect::from_min_size(corner, vec2(rect.width, rect.height) * self.scale)
    }
}

pub(crate) fn paint(painter: &Painter, annotation: &Annotation, sheet: Sheet, dark: bool) {
    let rect = sheet.rect(&annotation.rect);
    let color = if dark
        && !matches!(
            annotation.kind,
            AnnotationKind::Note | AnnotationKind::Highlight | AnnotationKind::Redaction
        ) {
        crate::night::color(annotation.color)
    } else {
        rgb(annotation.color)
    };
    // Значок заметки без собственного рисунка на странице не виден, поэтому
    // рисуется всегда.
    if annotation.kind == AnnotationKind::Note {
        painter.rect_filled(rect, 2.0, color);
        let side = rect.size().min_elem().min(22.0 * sheet.scale);
        let icon = Rect::from_center_size(rect.center(), Vec2::splat(side * 0.8));
        paint_icon(painter, icon, Icon::Note, Color32::from_gray(0x20));
        return;
    }
    if annotation.origin.is_some() {
        return;
    }
    match (annotation.kind, &annotation.body) {
        (AnnotationKind::Highlight, _) => {
            painter.rect_filled(rect, 0.0, color.gamma_multiply(0.45));
        }
        (AnnotationKind::Rectangle, _) => {
            let line = Stroke::new(2.0 * sheet.scale, color);
            painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        }
        (AnnotationKind::Redaction, _) => {
            painter.rect_filled(rect, 0.0, color.gamma_multiply(0.25));
            let line = Stroke::new(1.5 * sheet.scale, color);
            painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        }
        (kind, Body::Lines(own)) => {
            lines(
                painter,
                own,
                kind == AnnotationKind::Underline,
                color,
                sheet,
            );
        }
        (_, Body::Ink(own)) => ink(painter, own, color, sheet),
        (_, Body::Text(own)) => text(painter, annotation, own, sheet, color),
        _ => {}
    }
}

fn lines(painter: &Painter, own: &Lines, is_under: bool, color: Color32, sheet: Sheet) {
    for area in &own.areas {
        let strip = own.strip(area, is_under);
        let line = Stroke::new(strip.width * sheet.scale, color);
        painter.line_segment([sheet.point(strip.from), sheet.point(strip.to)], line);
    }
}

pub(crate) fn ink(painter: &Painter, own: &Ink, color: Color32, sheet: Sheet) {
    let color = color.gamma_multiply(f32::from(own.opacity) / 100.);
    let line = Stroke::new(own.width * sheet.scale, color);
    let radius = line.width / 2.0;
    for stroke in &own.strokes {
        let [first, .., last] = stroke.as_slice() else {
            if let Some(point) = stroke.first() {
                painter.circle_filled(sheet.point(*point), radius, color);
            }
            continue;
        };
        let path = stroke_path(*first, stroke, sheet);
        painter.add(PathShape::line(path, line));
        for end in [first, last] {
            painter.circle_filled(sheet.point(*end), radius, color);
        }
    }
}

fn text(painter: &Painter, annotation: &Annotation, own: &TextBox, sheet: Sheet, color: Color32) {
    let frame = Frame::new(&annotation.rect, own.turns);
    if annotation.contents.is_empty() {
        // Пустую надпись иначе не найти на странице.
        let line = Stroke::new(1.0, Color32::from_gray(0x90));
        let rect = sheet.rect(&annotation.rect);
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        return;
    }
    let family = family(painter.ctx());
    let font = FontId::new(own.size * sheet.scale, family);
    let angle = f32::from(own.turns % 4) * std::f32::consts::FRAC_PI_2;
    for line in own.lines(&annotation.contents, frame.width) {
        let galley = painter.layout_no_wrap(line.text, font.clone(), color);
        // Базовая линия совпадает с той, что будет записана в файл.
        let row = galley.rows.first();
        let base = row.and_then(|row| Some(row.pos.y + row.glyphs.first()?.pos.y));
        let Some(base) = base else {
            continue;
        };
        let corner = sheet.point(frame.point(line.x, line.y - base / sheet.scale));
        painter.add(Shape::Text(
            TextShape::new(corner, galley, color).with_angle(angle),
        ));
    }
}

/// Шрифт надписи. В первом кадре, пока egui его не приняла, — шрифт окна.
fn family(ctx: &Context) -> FontFamily {
    let family = FontFamily::Name(FAMILY.into());
    if ctx.fonts(|fonts| fonts.definitions().families.contains_key(&family)) {
        return family;
    }
    let data = FontData::from_static(ro_lettering::FONT);
    let place = InsertFontFamily {
        family,
        priority: FontPriority::Highest,
    };
    ctx.add_font(FontInsert::new(FAMILY, data, vec![place]));
    ctx.request_repaint();
    FontFamily::Proportional
}

/// Ластик и перо работают по одной и той же сглаженной кривой.
pub(crate) fn stroke_path(first: Point, stroke: &[Point], sheet: Sheet) -> Vec<Pos2> {
    let mut from = sheet.point(first);
    let mut path = vec![from];
    for part in curve(stroke) {
        let [one, two, to] = part.map(|point| sheet.point(point));
        let part = [from, one, two, to];
        let shape =
            CubicBezierShape::from_points_stroke(part, false, Color32::TRANSPARENT, Stroke::NONE);
        path.extend(shape.flatten(Some(0.2)).into_iter().skip(1));
        from = to;
    }
    path
}
