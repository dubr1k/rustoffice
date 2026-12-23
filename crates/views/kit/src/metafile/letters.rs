//! Надписи рисунка контурами установленных шрифтов.

use std::collections::HashMap;

use fontique::QueryFont;
use ro_metafile::{Horizontal, Lettering, Matrix, Vertical};
use skrifa::instance::{Location, Size};
use skrifa::outline::DrawSettings;
use skrifa::{FontRef, MetadataProvider, PathSink};
use vello_cpu::kurbo::{Affine, BezPath, Rect, Shape as _};

use super::Brush;
use crate::fonts::{SystemFonts, Wanted};

/// Поисков шрифта для редких символов на один рисунок.
const MAX_SEARCHES: usize = 64;

/// Шрифты одного рисунка.
#[derive(Default)]
pub(super) struct Typefaces {
    system: Option<SystemFonts>,
    known: HashMap<Wanted, Option<QueryFont>>,
    searches: usize,
}

impl Typefaces {
    /// Шрифт, в котором есть все символы строки, а если такого нет — ближайший.
    fn find(&mut self, text: &Lettering) -> Option<QueryFont> {
        let wanted = Wanted::new(&text.family, text.is_bold, text.is_italic);
        let system = self.system.get_or_insert_with(SystemFonts::new);
        let entry = self.known.entry(wanted.clone());
        let own = entry
            .or_insert_with(|| {
                system
                    .find(&wanted, "g")
                    .or_else(|| system.find(&wanted, ""))
            })
            .clone();
        if own.as_ref().is_some_and(|font| has_all(font, &text.text)) {
            return own;
        }
        self.searches += 1;
        if self.searches > MAX_SEARCHES {
            return own;
        }
        let symbols: String = text
            .text
            .chars()
            .filter(|symbol| is_drawn(*symbol))
            .collect();
        system.find(&wanted, &symbols).or(own)
    }
}

fn is_drawn(symbol: char) -> bool {
    !symbol.is_whitespace() && !symbol.is_control()
}

fn has_all(font: &QueryFont, text: &str) -> bool {
    font.charmap().is_some_and(|map| {
        let mut symbols = text.chars().filter(|symbol| is_drawn(*symbol));
        symbols.all(|symbol| map.map(u32::from(symbol)).is_some())
    })
}

struct Pen<'a>(&'a mut BezPath);

impl PathSink for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x, -y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x, -y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((cx0, -cy0), (x, -y));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to((cx0, -cy0), (cx1, -cy1), (x, -y));
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}

/// Рисует строку вместе с фоном и чертой.
pub(super) fn write(brush: &mut Brush, text: &Lettering) {
    let Some(found) = brush.faces.find(text) else {
        return;
    };
    let Ok(font) = FontRef::from_index(found.blob.as_ref(), found.index) else {
        return;
    };
    let axes = found.synthesis.variation_settings().iter();
    let axes = axes.map(|(tag, value)| (skrifa::Tag::new(&tag.to_be_bytes()), *value));
    let location: Location = font.axes().location(axes);
    let metrics = font.metrics(Size::unscaled(), &location);
    let widths = font.glyph_metrics(Size::unscaled(), &location);
    let outlines = font.outline_glyphs();
    let em = f64::from(metrics.units_per_em).max(1.0);
    let (ascent, descent) = (f64::from(metrics.ascent), f64::from(metrics.descent).abs());
    let unit = match text.is_line_height {
        true => text.size / (ascent + descent).max(1.0),
        false => text.size / em,
    };
    let slant = match found.synthesis.skew() {
        Some(angle) => f64::from(angle).to_radians().tan(),
        None => 0.0,
    };
    let mut whole = BezPath::new();
    let mut x = 0.0;
    for (index, symbol) in text.text.chars().enumerate() {
        let glyph = found.charmap().and_then(|map| map.map(u32::from(symbol)));
        let glyph = glyph.map(skrifa::GlyphId::new);
        if let Some(outline) = glyph.and_then(|glyph| outlines.get(glyph)) {
            let mut path = BezPath::new();
            let settings = DrawSettings::unhinted(Size::unscaled(), &location);
            if outline.draw(settings, &mut Pen(&mut path)).is_ok() {
                let lean = Affine::new([1.0, 0.0, -slant, 1.0, 0.0, 0.0]);
                path.apply_affine(Affine::translate((x, 0.0)) * Affine::scale(unit) * lean);
                whole.extend(path);
            }
        }
        let own = glyph.and_then(|glyph| widths.advance_width(glyph));
        let own = own.map_or(0.0, |width| f64::from(width) * unit);
        let step = text.steps.as_ref().and_then(|steps| steps.get(index));
        x += step.copied().unwrap_or(own);
    }
    let left = match text.horizontal {
        Horizontal::Left => 0.0,
        Horizontal::Center => -x / 2.0,
        Horizontal::Right => -x,
    };
    let top = match text.vertical {
        Vertical::Top => ascent * unit,
        Vertical::Baseline => 0.0,
        Vertical::Bottom => -descent * unit,
    };
    let shift = Matrix([1.0, 0.0, 0.0, 1.0, left, top]);
    let place = text.place.after(shift);
    let bar = |from: f64, to: f64| Rect::new(0.0, from, x, to).to_path(0.1);
    if let Some(color) = text.background {
        brush.placed(bar(-ascent * unit, descent * unit), place, color);
    }
    brush.placed(whole, place, text.color);
    let lines = [
        (text.is_underlined, metrics.underline, -0.1),
        (text.is_struck, metrics.strikeout, 0.3),
    ];
    for (_, known, spare) in lines.into_iter().filter(|(is_on, ..)| *is_on) {
        let (offset, thickness) = known.map_or((spare * em, em * 0.05), |line| {
            (f64::from(line.offset), f64::from(line.thickness))
        });
        let from = -offset * unit;
        brush.placed(bar(from, from + thickness * unit), place, text.color);
    }
}
