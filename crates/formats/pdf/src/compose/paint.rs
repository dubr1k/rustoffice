//! Строки, контуры и изображения на странице.

use krilla::color::rgb;
use krilla::geom::{Path, PathBuilder, Point, Rect, Size, Transform};
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, FillRule, Stroke};
use krilla::surface::Surface;
use krilla::text::{GlyphId, KrillaGlyph};
use ro_paper::{Area, Color, Contour, Drawing, Item, Line, Matrix, Picture, Step};

use super::resource::Resources;

/// Рисует элемент. Невидимое и повреждённое пропускается.
pub(super) fn item(surface: &mut Surface, resources: &mut Resources, item: &Item, page: Area) {
    let clip = item.clip.filter(|clip| !clip.contains(&page));
    let path = match clip {
        None => None,
        Some(clip) if clip.is_empty() => return,
        Some(clip) => {
            let Some(rect) = Rect::from_ltrb(clip.left, clip.top, clip.right, clip.bottom) else {
                return;
            };
            let mut path = PathBuilder::new();
            path.push_rect(rect);
            path.finish()
        }
    };
    if let Some(path) = &path {
        surface.push_clip_path(path, &FillRule::NonZero);
    }
    match &item.drawing {
        Drawing::Line(line) => text(surface, resources, line),
        Drawing::Contour(own) => contour(surface, own),
        Drawing::Picture(own) => picture(surface, resources, own),
    }
    if path.is_some() {
        surface.pop();
    }
}

fn transform(matrix: Matrix) -> Transform {
    let [a, b, c, d, e, f] = matrix.0;
    Transform::from_row(a, b, c, d, e, f)
}

fn opacity(color: Color) -> NormalizedF32 {
    NormalizedF32::new(f32::from(color[3]) / 255.0).unwrap_or(NormalizedF32::ONE)
}

fn fill(color: Color) -> Fill {
    Fill {
        paint: rgb::Color::new(color[0], color[1], color[2]).into(),
        opacity: opacity(color),
        rule: FillRule::NonZero,
    }
}

fn text(surface: &mut Surface, resources: &mut Resources, line: &Line) {
    let is_valid = line.size > 0.0 && line.size.is_finite() && line.place.is_finite();
    let is_shown = line.color[3] > 0 && !line.glyphs.is_empty();
    let is_whole = line.glyphs.iter().all(|glyph| {
        let is_placed = [glyph.at[0], glyph.at[1], glyph.advance];
        line.text.get(glyph.source.clone()).is_some() && is_placed.iter().all(|n| n.is_finite())
    });
    if !(is_valid && is_shown && is_whole) {
        return;
    }
    let Some(font) = resources.font(&line.face) else {
        return;
    };
    // Место каждой буквы известно, поэтому ширина — расстояние до следующей.
    let mut glyphs = Vec::with_capacity(line.glyphs.len());
    for (index, glyph) in line.glyphs.iter().enumerate() {
        let next = line.glyphs.get(index + 1);
        let advance = next.map_or(glyph.advance, |next| next.at[0] - glyph.at[0]);
        glyphs.push(KrillaGlyph::new(
            GlyphId::new(glyph.id),
            advance / line.size,
            0.0,
            -glyph.at[1] / line.size,
            0.0,
            glyph.source.clone(),
            None,
        ));
    }
    let start = line.glyphs[0].at[0];
    surface.push_transform(&transform(line.place));
    surface.set_stroke(None);
    surface.set_fill(Some(fill(line.color)));
    surface.draw_glyphs(
        Point::from_xy(start, 0.0),
        &glyphs,
        font,
        &line.text,
        line.size,
        !line.face.may_embed,
    );
    surface.pop();
}

fn path(steps: &[Step]) -> Option<Path> {
    let mut path = PathBuilder::new();
    let is_finite = |points: &[[f32; 2]]| points.iter().flatten().all(|n| n.is_finite());
    for step in steps {
        match step {
            Step::Move([x, y]) if is_finite(&[[*x, *y]]) => path.move_to(*x, *y),
            Step::Line([x, y]) if is_finite(&[[*x, *y]]) => path.line_to(*x, *y),
            Step::Curve(points) if is_finite(points) => {
                let [[a, b], [c, d], [x, y]] = *points;
                path.cubic_to(a, b, c, d, x, y);
            }
            Step::Close => path.close(),
            _ => return None,
        }
    }
    path.finish()
}

fn contour(surface: &mut Surface, contour: &Contour) {
    let fill = contour.fill.filter(|color| color[3] > 0).map(fill);
    let stroke = contour.stroke.filter(|own| own.color[3] > 0);
    let stroke = stroke.filter(|own| own.width > 0.0 && own.width.is_finite());
    if fill.is_none() && stroke.is_none() {
        return;
    }
    let Some(path) = path(&contour.steps) else {
        return;
    };
    surface.set_fill(fill);
    surface.set_stroke(stroke.map(|own| Stroke {
        paint: rgb::Color::new(own.color[0], own.color[1], own.color[2]).into(),
        width: own.width,
        opacity: opacity(own.color),
        ..Stroke::default()
    }));
    surface.draw_path(&path);
}

fn picture(surface: &mut Surface, resources: &mut Resources, picture: &Picture) {
    let opacity = NormalizedF32::new(picture.opacity.clamp(0.0, 1.0));
    let (Some(opacity), Some(size)) = (opacity, Size::from_wh(1.0, 1.0)) else {
        return;
    };
    if !picture.place.is_finite() || opacity.get() == 0.0 {
        return;
    }
    let cut = match &picture.cut {
        None => None,
        Some(steps) => match path(steps) {
            Some(path) => Some(path),
            None => return,
        },
    };
    let image = resources.image(&picture.pixels);
    if let Some(cut) = &cut {
        surface.push_clip_path(cut, &FillRule::NonZero);
    }
    surface.push_transform(&transform(picture.place));
    surface.push_opacity(opacity);
    surface.draw_image(image, size);
    surface.pop();
    surface.pop();
    if cut.is_some() {
        surface.pop();
    }
}
