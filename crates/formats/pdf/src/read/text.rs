//! Текстовый слой: символы собираются в строки по положению на странице.

use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Affine, BezPath, Point, Rect, Vec2};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, RenderContent, SoftMask, interpret_page,
};
use ro_pdf::TextFragment;

use super::geometry::{bounds, to_page};

/// Высота строки над базовой линией и под ней в долях кегля.
const ASCENT: f64 = 0.8;
const DESCENT: f64 = -0.2;

#[derive(Default)]
pub(crate) struct TextReader {
    settings: InterpreterSettings,
}

pub(super) struct Extracted {
    pub text: Vec<TextFragment>,
    pub images: Vec<ro_pdf::Rect>,
    pub angled_images: Vec<usize>,
    pub ocr: Vec<ro_pdf::OcrLayer>,
    pub unknown_layer: bool,
}

impl TextReader {
    /// Фрагменты текста и области изображений. Текст пометок не входит.
    pub(super) fn read(&self, page: &Page<'_>) -> Extracted {
        let area = page_area(page);
        let cache = InterpreterCache::new();
        let settings = InterpreterSettings {
            render_content: RenderContent::PAGE,
            ..self.settings.clone()
        };
        let mut context = Context::new(to_page(page), area, &cache, page.xref(), settings);
        let mut reading = Reading {
            lines: Collector::new(area),
            repeats: Repeats::default(),
            hidden: String::new(),
            start: None,
            ambiguous: false,
        };
        interpret_page(page, &mut context, &mut reading);
        let mut collector = reading.lines.finish();
        let mut ocr = Vec::new();
        if let Some(start) = reading.start
            && !reading.ambiguous
            && let Some(layers) = crate::write::restore_ocr(page, &reading.hidden)
            && matches_positions(&collector.fragments[start..], &layers)
        {
            // Адреса строк относятся к обычному содержимому страницы.
            // Слова отдельного слоя появляются в поиске только по одному разу.
            collector.fragments.truncate(start);
            ocr = layers;
        }
        Extracted {
            text: collector.fragments,
            images: collector.images,
            angled_images: collector.angled_images,
            unknown_layer: reading.start.is_some() && ocr.is_empty(),
            ocr,
        }
    }
}

/// Даже при верной записи операторов оставленная сканом матрица может
/// сдвинуть текст. Сверяем места и порядок с результатом интерпретации.
fn matches_positions(lines: &[TextFragment], layers: &[ro_pdf::OcrLayer]) -> bool {
    let mut lines = lines.iter();
    let mut current = None;
    let mut rest = "";
    for word in layers.iter().flat_map(|layer| &layer.words) {
        if rest.is_empty() {
            let Some(line) = lines.next() else {
                return false;
            };
            current = Some(line.rect);
            rest = &line.text;
        }
        let Some(next) = rest.strip_prefix(word.text.trim()) else {
            return false;
        };
        if !current.is_some_and(|rect| rect.intersects(&word.rect)) {
            return false;
        }
        rest = next.trim_start();
    }
    rest.is_empty() && lines.next().is_none()
}

/// Видимая страница в её собственных координатах.
pub(crate) fn page_area(page: &Page<'_>) -> Rect {
    let (width, height) = page.render_dimensions();
    Rect::new(0.0, 0.0, f64::from(width), f64::from(height))
}

/// Символ на странице. Единица ширины — тысячная доля кегля.
pub(crate) struct Letter {
    pub text: String,
    pub place: Affine,
    pub width: f64,
    pub em: f64,
}

impl Letter {
    pub fn new(glyph: &Glyph<'_>, place: Affine) -> Self {
        let text = match glyph.as_unicode() {
            Some(BfString::Char(symbol)) => symbol.to_string(),
            Some(BfString::String(text)) => text,
            None => String::new(),
        };
        // У Type 3 единица своя, кегль оценивается по ширине символа.
        let (width, em) = match glyph {
            Glyph::Outline(glyph) => (f64::from(glyph.advance_width().unwrap_or(500.0)), 1000.0),
            Glyph::Type3(glyph) => {
                let width = f64::from(glyph.advance_width().unwrap_or(0.0)).abs();
                (width, width * 2.0)
            }
        };
        Self {
            text: text.chars().filter(|symbol| !symbol.is_control()).collect(),
            place,
            width,
            em,
        }
    }

    /// Место символа вместе с высотой строки.
    pub fn bounds(&self) -> Rect {
        let shape = Rect::new(0.0, DESCENT * self.em, self.width, ASCENT * self.em);
        self.place.transform_rect_bbox(shape)
    }
}

/// Буквы с обводкой приходят дважды: заливкой и чертой.
#[derive(Default)]
pub(crate) struct Repeats {
    filled: Option<(Affine, usize)>,
}

impl Repeats {
    pub fn is_repeat(&mut self, run: &GlyphRun<'_, '_>, place: Affine, mode: &DrawMode) -> bool {
        let glyphs = run.glyphs();
        let own = glyphs.first();
        let own = own.map(|glyph| (place * glyph.transform(), glyphs.len()));
        match mode {
            DrawMode::Fill(_) => {
                self.filled = own;
                false
            }
            DrawMode::Stroke(_) => own.is_some() && self.filled.take() == own,
            DrawMode::FillAndStroke(..) | DrawMode::Invisible => false,
        }
    }
}

/// Символ внутри строки: его номер и байты текста.
pub(crate) type Part = (usize, std::ops::Range<usize>);

#[derive(Default)]
struct Line {
    text: String,
    parts: Vec<Part>,
    rect: Option<Rect>,
    /// Направление письма и точка, где закончился последний символ.
    direction: Vec2,
    end: Point,
    size: f64,
}

#[derive(Default)]
pub(crate) struct Collector {
    area: Rect,
    line: Line,
    pub fragments: Vec<TextFragment>,
    /// Из каких символов сложена каждая строка, если это спрашивали.
    pub parts: Vec<Vec<Part>>,
    pub images: Vec<ro_pdf::Rect>,
    pub angled_images: Vec<usize>,
}

impl Collector {
    pub fn new(area: Rect) -> Self {
        Self {
            area,
            ..Self::default()
        }
    }

    pub fn finish(mut self) -> Self {
        self.finish_line();
        self
    }

    fn finish_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        let Some(rect) = line.rect.filter(|_| !line.text.trim().is_empty()) else {
            return;
        };
        // Пробелы по краям в текст строки не входят.
        let start = line.text.len() - line.text.trim_start().len();
        let end = line.text.trim_end().len();
        let inside = line
            .parts
            .into_iter()
            .filter(|(_, range)| range.start >= start && range.end <= end);
        let inside = inside.map(|(symbol, range)| (symbol, range.start - start..range.end - start));
        self.parts.push(inside.collect());
        self.fragments.push(TextFragment {
            text: line.text.trim().to_owned(),
            rect: bounds(Affine::IDENTITY, rect),
        });
    }

    /// `number` — номер символа для того, кто ищет его место в потоке.
    pub fn letter(&mut self, letter: &Letter, number: Option<usize>) {
        let (text, transform) = (&letter.text, letter.place);
        let (advance, em) = (letter.width, letter.em);
        let rect = letter.bounds();
        let visible = rect.x0.is_finite() && rect.y0.is_finite() && rect.overlaps(self.area);
        if text.is_empty() || !visible {
            return;
        }
        let start = transform * Point::ZERO;
        let end = transform * Point::new(advance, 0.0);
        let size = (transform * Point::new(0.0, em) - start).hypot();
        let direction = (end - start)
            .hypot2()
            .gt(&0.0)
            .then(|| (end - start).normalize());
        let direction = direction.unwrap_or(self.line.direction);
        let gap = start - self.line.end;
        let along = gap.dot(self.line.direction);
        let across = gap.cross(self.line.direction).abs();
        let limit = size.max(self.line.size);
        let continues = self.line.rect.is_some()
            && direction.dot(self.line.direction) > 0.99
            && across < limit * 0.3
            && (-limit * 0.5..limit * 1.5).contains(&along);
        if !continues {
            self.finish_line();
        } else if along > limit * 0.18 && !self.line.text.ends_with(' ') && text != " " {
            self.line.text.push(' ');
        }
        let start = self.line.text.len();
        self.line.text.push_str(text);
        if let Some(number) = number {
            let range = start..self.line.text.len();
            self.line.parts.push((number, range));
        }
        // Пробел в конце строки не расширяет её область.
        if !text.trim().is_empty() {
            self.line.rect = Some(self.line.rect.map_or(rect, |known| known.union(rect)));
        }
        self.line.direction = direction;
        self.line.end = end;
        self.line.size = size;
    }

    /// Изображение, которое занимает прямоугольник `shape` до преобразования.
    /// Слишком мелкое пропускается.
    pub fn image(&mut self, place: Affine, shape: Rect) -> bool {
        let rect = place.transform_rect_bbox(shape).intersect(self.area);
        let is_seen = rect.width() >= 1.0 && rect.height() >= 1.0;
        if is_seen {
            if crate::extract::is_angled(place) {
                self.angled_images.push(self.images.len());
            }
            self.images.push(bounds(Affine::IDENTITY, rect));
        }
        is_seen
    }
}

struct Reading {
    lines: Collector,
    repeats: Repeats,
    hidden: String,
    start: Option<usize>,
    ambiguous: bool,
}

impl<'a> Device<'a> for Reading {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if self.repeats.is_repeat(run, props.transform, mode) {
            return;
        }
        let hidden = matches!(mode, DrawMode::Invisible);
        if hidden && self.start.is_none() {
            self.lines.finish_line();
            self.start = Some(self.lines.fragments.len());
        } else if !hidden && self.start.is_some() {
            self.ambiguous = true;
        }
        for glyph in run.glyphs() {
            let letter = Letter::new(glyph, props.transform * glyph.transform());
            if hidden && !self.ambiguous {
                if letter.text.is_empty()
                    || self.hidden.len() + letter.text.len() > 2 * 1024 * 1024
                    || !letter.bounds().overlaps(self.lines.area)
                {
                    self.ambiguous = true;
                } else {
                    self.hidden.push_str(&letter.text);
                }
            }
            self.lines.letter(&letter, None);
        }
    }
    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let (width, height) = (image.width(), image.height());
        let shape = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        self.lines.image(props.transform, shape);
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
