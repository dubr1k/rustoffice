//! Строки текста: буквы со шрифтом, подложка, подчёркивание, зачёркивание.

use std::sync::Arc;

use egui::epaint::TextShape;
use egui::epaint::text::{Galley, Glyph as Symbol, LayoutJob, PlacedRow, TextFormat};
use egui::{Color32, vec2};
use ro_paper::{Drawing, Glyph, Line, Matrix, Picture, Step, Stroke};

use super::{Converter, color, figure};
use crate::fonts::Source;
use crate::textures;

/// Наклон букв, когда у шрифта нет своего курсива.
const SLANT: f32 = 0.21;

/// Как показать надпись целиком.
struct Look {
    place: Matrix,
    fallback: Color32,
    text: Option<Color32>,
    opacity: f32,
}

impl Look {
    fn paint(&self, own: Color32) -> Color32 {
        let own = match own == Color32::PLACEHOLDER {
            true => self.fallback,
            false => own,
        };
        match self.opacity < 1.0 {
            true => own.gamma_multiply(self.opacity.max(0.0)),
            false => own,
        }
    }

    fn stroke(&self, own: egui::Stroke) -> Option<Stroke> {
        figure::stroke(egui::Stroke::new(own.width, self.paint(own.color)))
    }
}

/// Символ строки и его оформление.
struct Cell<'a> {
    symbol: &'a Symbol,
    section: usize,
}

/// Соседние буквы одного шрифта и оформления.
struct Run<'a> {
    source: Arc<Source>,
    format: &'a TextFormat,
    symbols: Vec<&'a Symbol>,
}

/// Идёт по тексту вместе с символами вёрстки, чтобы найти их оформление.
struct Reader<'a> {
    job: &'a LayoutJob,
    byte: usize,
    section: usize,
}

impl<'a> Reader<'a> {
    fn row(&mut self, row: &'a PlacedRow) -> Vec<Cell<'a>> {
        let mut cells = Vec::with_capacity(row.row.glyphs.len());
        for symbol in &row.row.glyphs {
            while self.section + 1 < self.job.sections.len()
                && self.job.sections[self.section].byte_range.end.0 <= self.byte
            {
                self.section += 1;
            }
            cells.push(Cell {
                symbol,
                section: self.section,
            });
            // Знак сокращения в конце строки в тексте не записан.
            let rest = self.job.text.get(self.byte..).unwrap_or_default();
            if rest.starts_with(symbol.chr) {
                self.byte += symbol.chr.len_utf8();
            }
        }
        if row.ends_with_newline {
            self.byte += 1;
        }
        cells
    }
}

impl Converter<'_> {
    pub(super) fn text(&mut self, own: &TextShape) {
        let galley: &Galley = &own.galley;
        let look = Look {
            place: Matrix::shift(own.pos.x, own.pos.y).after(Matrix::turn(own.angle)),
            fallback: own.fallback_color,
            text: own.override_text_color,
            opacity: own.opacity_factor,
        };
        if galley.job.sections.is_empty() || look.opacity <= 0.0 {
            return;
        }
        let mut reader = Reader {
            job: &galley.job,
            byte: 0,
            section: 0,
        };
        for row in &galley.rows {
            let cells = reader.row(row);
            let place = look.place.after(Matrix::shift(row.pos.x, row.pos.y));
            let look = Look { place, ..look };
            self.backgrounds(&look, &galley.job, &cells);
            self.letters(&look, &galley.job, &cells);
            self.rules(&look, &galley.job, &cells);
            if let Some(stroke) = look.stroke(own.underline) {
                let bottom = row.row.size.y;
                self.rule(&look, (0.0, row.row.size.x), bottom, stroke);
            }
        }
    }

    fn rule(&mut self, look: &Look, (left, right): (f32, f32), y: f32, stroke: Stroke) {
        let ends = [[left, y], [right, y]].map(|end| look.place.apply(end));
        let steps = vec![Step::Move(ends[0]), Step::Line(ends[1])];
        self.contour(steps, None, Some(stroke));
    }

    fn backgrounds(&mut self, look: &Look, job: &LayoutJob, cells: &[Cell<'_>]) {
        for part in cells.chunk_by(|one, other| one.section == other.section) {
            let format = &job.sections[part[0].section].format;
            let fill = look.paint(format.background);
            let stroke = look.stroke(format.background_stroke);
            if fill.a() == 0 && stroke.is_none() {
                continue;
            }
            let (first, last) = (part[0].symbol, part[part.len() - 1].symbol);
            let rect = first.font_rect().union(last.font_rect());
            let margin = format.background_margin;
            let grow = format.expand_bg;
            let (left, right) = (
                f32::from(margin.left) + grow,
                f32::from(margin.right) + grow,
            );
            let (top, bottom) = (
                f32::from(margin.top) + grow,
                f32::from(margin.bottom) + grow,
            );
            let corners = [
                rect.left_top() + vec2(-left, -top),
                rect.right_top() + vec2(right, -top),
                rect.right_bottom() + vec2(right, bottom),
                rect.left_bottom() + vec2(-left, bottom),
            ];
            let [first, second, third, fourth] =
                corners.map(|corner| look.place.apply([corner.x, corner.y]));
            let steps = vec![
                Step::Move(first),
                Step::Line(second),
                Step::Line(third),
                Step::Line(fourth),
                Step::Close,
            ];
            let fill = (fill.a() > 0).then(|| color(fill));
            self.contour(steps, fill, stroke);
        }
    }

    /// Подчёркивание и зачёркивание. Соседние части с одинаковой линией
    /// сливаются.
    fn rules(&mut self, look: &Look, job: &LayoutJob, cells: &[Cell<'_>]) {
        for is_under in [true, false] {
            let mut open: Option<(egui::Stroke, f32, (f32, f32))> = None;
            for cell in cells {
                let format = &job.sections[cell.section].format;
                let rect = cell.symbol.font_rect();
                let (stroke, y) = match is_under {
                    true => (format.underline, rect.bottom()),
                    false => (format.strikethrough, rect.center().y),
                };
                match &mut open {
                    Some((known, at, (_, right))) if *known == stroke && *at == y => {
                        *right = rect.right();
                    }
                    _ => {
                        let next = Some((stroke, y, (rect.left(), rect.right())));
                        let last = std::mem::replace(&mut open, next);
                        self.close(look, last);
                    }
                }
            }
            self.close(look, open);
        }
    }

    fn close(&mut self, look: &Look, line: Option<(egui::Stroke, f32, (f32, f32))>) {
        if let Some((stroke, y, ends)) = line
            && let Some(stroke) = look.stroke(stroke)
        {
            self.rule(look, ends, y, stroke);
        }
    }

    fn letters(&mut self, look: &Look, job: &LayoutJob, cells: &[Cell<'_>]) {
        let mut run: Option<Run<'_>> = None;
        let mut section = usize::MAX;
        for cell in cells {
            let (symbol, format) = (cell.symbol, &job.sections[cell.section].format);
            let same = run.as_ref().filter(|_| section == cell.section);
            section = cell.section;
            // Место рисунка или табуляции: букв здесь нет.
            let is_gap = symbol.chr.is_control()
                || (symbol.chr.is_whitespace() && format.extra_letter_spacing != 0.0);
            let is_tail = symbol.advance_width == 0.0 && symbol.uv_rect.is_nothing();
            let source = match same {
                // Диакритика и продолжение слитной буквы — тем же шрифтом.
                Some(run) if is_tail => Some(Arc::clone(&run.source)),
                _ if is_gap || symbol.is_color => None,
                _ => {
                    let family = &format.font_id.family;
                    self.library.source(family, symbol.chr, &format.coords)
                }
            };
            let is_same = match (same, &source) {
                (Some(run), Some(source)) => Arc::ptr_eq(&run.source, source),
                _ => false,
            };
            if !is_same && let Some(run) = run.take() {
                self.run(look, &run);
            }
            match (source, &mut run) {
                (Some(_), Some(run)) => run.symbols.push(symbol),
                (Some(source), run) => {
                    *run = Some(Run {
                        source,
                        format,
                        symbols: vec![symbol],
                    });
                }
                (None, _) if !is_gap => self.raster(look, format, symbol),
                (None, _) => {}
            }
        }
        if let Some(run) = run {
            self.run(look, &run);
        }
    }

    fn run(&mut self, look: &Look, run: &Run<'_>) {
        let Run {
            source,
            format,
            symbols,
        } = run;
        let text: String = symbols.iter().map(|symbol| symbol.chr).collect();
        if text.trim().is_empty() {
            return;
        }
        let color = color(look.paint(look.text.unwrap_or(format.color)));
        let size = format.font_id.size * source.scale;
        let origin = symbols[0].pos;
        let drop = source.drop.0 * size + source.drop.1;
        let mut place = look.place.after(Matrix::shift(origin.x, origin.y + drop));
        if format.italics {
            place = place.after(Matrix([1.0, 0.0, -SLANT, 1.0, 0.0, 0.0]));
        }
        let glyphs = match source.shape(&text) {
            Some(shaped) => joined(&shaped, symbols, &text, size),
            None => single(source, symbols),
        };
        self.push(Drawing::Line(Line {
            face: Arc::clone(&source.face),
            size,
            color,
            place,
            text,
            glyphs,
        }));
    }

    /// Знак, который нарисован точками: цветной или без шрифта в файле.
    fn raster(&mut self, look: &Look, format: &TextFormat, symbol: &Symbol) {
        let area = symbol.uv_rect;
        if area.is_nothing() {
            return;
        }
        let atlas = (self.atlas)();
        let [width, height] = atlas.resolution();
        let [left, top] = area.min.map(usize::from);
        let [right, bottom] = area.max.map(usize::from);
        if right > width || bottom > height || left >= right || top >= bottom {
            self.has_losses = true;
            return;
        }
        let rows = (top..bottom).flat_map(|row| {
            let start = row * width;
            atlas.pixels()[start + left..start + right].iter().copied()
        });
        let part = egui::ColorImage::new([right - left, bottom - top], rows.collect());
        let paint = look.paint(look.text.unwrap_or(format.color));
        let [red, green, blue, alpha] = color(paint);
        let tint = match symbol.is_color {
            true => [255; 3],
            false => [red, green, blue],
        };
        let Some(pixels) = textures::plain(&part, tint) else {
            return;
        };
        let corner = symbol.pos + area.offset;
        let place = Matrix([area.size.x, 0.0, 0.0, area.size.y, corner.x, corner.y]);
        self.push(Drawing::Picture(Picture {
            pixels: Arc::new(pixels),
            place: look.place.after(place),
            cut: None,
            opacity: f32::from(alpha) / 255.0,
        }));
    }
}

/// Буквы после подстановок на местах символов вёрстки.
fn joined(
    shaped: &[crate::fonts::Shaped],
    symbols: &[&Symbol],
    text: &str,
    size: f32,
) -> Vec<Glyph> {
    // Номер символа по его началу в тексте.
    let starts: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let origin = symbols[0].pos;
    let mut glyphs: Vec<Glyph> = Vec::with_capacity(shaped.len());
    let mut pen = 0.0;
    let mut last = usize::MAX;
    for (index, own) in shaped.iter().enumerate() {
        let symbol = starts.binary_search(&own.cluster).unwrap_or(0);
        let symbol = symbols[symbol.min(symbols.len() - 1)];
        if own.cluster != last {
            pen = symbol.pos.x - origin.x;
            last = own.cluster;
        }
        let next = shaped[index..]
            .iter()
            .find(|next| next.cluster != own.cluster);
        let end = next.map_or(text.len(), |next| next.cluster);
        let rise = symbol.pos.y - origin.y;
        glyphs.push(Glyph {
            id: own.id,
            source: own.cluster..end.max(own.cluster),
            at: [pen + own.shift[0] * size, rise - own.shift[1] * size],
            advance: own.advance * size,
        });
        pen += own.advance * size;
    }
    glyphs
}

/// Буквы по одной, без подстановок.
fn single(source: &Source, symbols: &[&Symbol]) -> Vec<Glyph> {
    let origin = symbols[0].pos;
    let mut at = 0;
    let mut glyphs = Vec::with_capacity(symbols.len());
    for symbol in symbols {
        let start = at;
        at += symbol.chr.len_utf8();
        if let Some(id) = source.plain(symbol.chr) {
            let shift = symbol.pos - origin;
            glyphs.push(Glyph {
                id,
                source: start..at,
                at: [shift.x, shift.y],
                advance: symbol.advance_width,
            });
        }
    }
    glyphs
}
