//! Исходный растр одного выбранного объекта. Разбор происходит по запросу,
//! без сохранения распакованных изображений всех страниц в модели.

mod pixels;
mod project;

use std::sync::Arc;

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::content::TypedIter;
use hayro_interpret::hayro_syntax::object::{Dict, Name, ObjectIdentifier, Stream};
use hayro_interpret::hayro_syntax::page::{Page as Source, Resources};
use hayro_interpret::kurbo::{Affine, BezPath, Rect};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, RenderContent, SoftMask, interpret, interpret_page,
};
use ro_i18n::Phrase;
use ro_paper::Pixels;
use ro_pdf::{Annotation, AnnotationKind, Body, Page, PageSource, Part};

use crate::file::guarded;
use crate::read::geometry::{to_page, turned};
use crate::read::text::{Collector, page_area};
use crate::{PdfError, PdfFile};

pub(crate) fn is_angled(place: Affine) -> bool {
    pixels::orientation(place).is_err()
}

fn unavailable() -> PdfError {
    PdfError::Picture(Phrase::new(
        "не удалось извлечь отдельное изображение, выделите область страницы",
        "could not extract a single image, select a page region",
    ))
}

fn check_area(page: &Page, rect: ro_pdf::Rect) -> Result<(), PdfError> {
    if page.may_hide_data(&rect) {
        return Err(PdfError::Picture(Phrase::new(
            "изображение пересекает область удаления данных или неизвестную пометку",
            "the image overlaps a redaction or an unknown annotation",
        )));
    }
    Ok(())
}

impl PdfFile {
    /// Для фильтров нужен растр без скрытых полей. Видимая рамка в
    /// page.images уже ограничена CropBox, проверяем исходную матрицу.
    pub fn extract_scan(&self, page: &Page) -> Result<Pixels, PdfError> {
        guarded(|| {
            check_area(page, page.bounds())?;
            if !page.image_edits.is_empty() || page.turns != 0 || page.images.len() != 1 {
                return Err(unavailable());
            }
            extract(self, page, Target::Scan)
        })
    }

    /// Для поворотов на четверть оборота и отражений возвращает весь
    /// исходный растр. Для произвольной матрицы — видимую часть объекта
    /// в прозрачной рамке без соседних объектов страницы.
    pub fn extract_image(&self, page: &Page, index: usize) -> Result<Pixels, PdfError> {
        self.image_pixels(page, index, Mode::Copy)
    }

    /// В буфер можно вернуть исходную сетку без поворота, если она целиком
    /// видна. При обрезке копируется только видимая проекция.
    pub fn extract_image_for_clipboard(
        &self,
        page: &Page,
        index: usize,
    ) -> Result<Pixels, PdfError> {
        self.image_pixels(page, index, Mode::Clipboard)
    }

    /// При вырезании удаляется целый объект. Не заменяем его проекцией,
    /// которая могла бы содержать только часть исходного изображения.
    pub fn extract_image_for_cut(&self, page: &Page, index: usize) -> Result<Pixels, PdfError> {
        self.image_pixels(page, index, Mode::Cut)
    }

    /// Для замены на том же месте. Учитываем собственную маску картинки,
    /// но не непрозрачность внешней группы: её применит сам оператор PDF.
    pub fn extract_image_for_edit(&self, page: &Page, index: usize) -> Result<Pixels, PdfError> {
        self.image_pixels(page, index, Mode::Replacement)
    }

    fn image_pixels(&self, page: &Page, index: usize, mode: Mode) -> Result<Pixels, PdfError> {
        guarded(|| {
            let rect = page.part_rect(Part::Image(index)).ok_or_else(unavailable)?;
            check_area(page, rect)?;
            extract(self, page, Target::Page(index, mode))
        })
    }

    /// Растровый штамп по его собственному потоку внешнего вида. У соседней
    /// пометки может быть такая же рамка, поэтому координаты для поиска не годятся.
    pub fn extract_stamp(&self, page: &Page, mark: &Annotation) -> Result<Pixels, PdfError> {
        guarded(|| {
            if mark.kind != AnnotationKind::Stamp || !page.annotations.contains(mark) {
                return Err(unavailable());
            }
            check_area(page, mark.rect)?;
            if let Body::Picture(picture) = &mark.body {
                // Новая пометка уже повёрнута вместе со страницей.
                return pixels::picture(picture, 0, 1.);
            }
            let id = mark.origin.ok_or_else(unavailable)?;
            extract(self, page, Target::Stamp(id))
        })
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Copy,
    Clipboard,
    Cut,
    Replacement,
}

#[derive(Clone, Copy)]
enum Target {
    Page(usize, Mode),
    Scan,
    Stamp((u32, u16)),
}

fn extract(file: &PdfFile, page: &Page, target: Target) -> Result<Pixels, PdfError> {
    let imported;
    let (pdf, index) = match &page.source {
        PageSource::File(index) => (&file.pdf, *index),
        PageSource::Import(import, index) => {
            imported = Pdf::new(Arc::new(Arc::clone(&import.bytes))).map_err(|_| unavailable())?;
            (&imported, *index)
        }
        PageSource::Blank => return Err(unavailable()),
    };
    let source = pdf.pages().get(index).ok_or_else(unavailable)?;
    let area = page_area(source);
    let mut reader = Reader {
        target,
        area,
        collector: Collector::new(area),
        replacement: match target {
            Target::Page(index, _) => page
                .image_edits
                .get(&index)
                .and_then(|edit| edit.picture.as_ref()),
            _ => None,
        },
        turns: page.turns,
        alpha: Vec::new(),
        clips: Vec::new(),
        project: matches!(target, Target::Page(index, Mode::Copy | Mode::Clipboard) if !page.image_edits.contains_key(&index)),
        result: None,
        composite: false,
    };
    let cache = InterpreterCache::new();
    let settings = InterpreterSettings {
        render_content: RenderContent::PAGE,
        ..InterpreterSettings::default()
    };
    let base = to_page(source);
    match target {
        Target::Page(..) | Target::Scan => {
            let mut context = Context::new(base, area, &cache, source.xref(), settings);
            interpret_page(source, &mut context, &mut reader);
            if matches!(target, Target::Scan) && reader.composite {
                return Err(unavailable());
            }
        }
        Target::Stamp(id) => {
            let look = appearance(source, id).ok_or_else(unavailable)?;
            let dict = look.dict();
            let resources = dict.get::<Dict<'_>>("Resources").map(Resources::new);
            let resources = resources.as_ref().unwrap_or_else(|| source.resources());
            let matrix = dict
                .get::<[f64; 6]>("Matrix")
                .map(Affine::new)
                .unwrap_or(Affine::IDENTITY);
            let mut context = Context::new(base * matrix, area, &cache, source.xref(), settings);
            let data = look.decoded_data().map_err(|_| unavailable())?;
            interpret(TypedIter::new(&data), resources, &mut context, &mut reader);
            if reader.composite {
                return Err(unavailable());
            }
        }
    }
    reader.result.ok_or_else(unavailable)?
}

fn appearance<'a>(page: &Source<'a>, (number, generation): (u32, u16)) -> Option<Stream<'a>> {
    let id = ObjectIdentifier::new(number, i32::from(generation));
    let mark = page.xref().get::<Dict<'a>>(id)?;
    let look = mark.get::<Dict<'a>>("AP")?;
    if let Some(stream) = look.get::<Stream<'a>>("N") {
        return Some(stream);
    }
    let states = look.get::<Dict<'a>>("N")?;
    let state = match mark.get::<Name<'a>>("AS") {
        Some(state) => state,
        None => {
            let mut keys = states.keys();
            let only = keys.next()?;
            if keys.next().is_some() {
                return None;
            }
            only
        }
    };
    states.get::<Stream<'a>>(state.as_ref())
}

struct Reader<'p> {
    replacement: Option<&'p ro_pdf::Picture>,
    area: Rect,
    target: Target,
    collector: Collector,
    turns: u8,
    alpha: Vec<(Option<f32>, bool)>,
    clips: Vec<Option<Rect>>,
    project: bool,
    result: Option<Result<Pixels, PdfError>>,
    composite: bool,
}

impl Reader<'_> {
    fn group(&self) -> (Option<f32>, bool) {
        self.alpha.last().copied().unwrap_or((Some(1.0), true))
    }

    fn clip(&self) -> Option<Rect> {
        self.clips.last().copied().unwrap_or(Some(self.area))
    }

    fn push_window(&mut self, rect: Option<Rect>) {
        let next = self
            .clip()
            .zip(rect.filter(|rect| rect.is_finite()))
            .map(|(a, b)| a.intersect(b));
        self.clips.push(next);
    }
}

impl<'a> Device<'a> for Reader<'_> {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {
        self.composite = true;
    }
    fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {
        self.composite = true;
    }
    fn push_clip_path(&mut self, clip: &ClipPath) {
        self.push_window(project::rectangle(&clip.path));
    }
    fn push_clip_rect(&mut self, rect: &Rect) {
        self.push_window(Some(*rect));
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn push_transparency_group(
        &mut self,
        alpha: f32,
        mask: Option<SoftMask<'a>>,
        blend: BlendMode,
    ) {
        // Отдельная маска группы не сводится к маске самого растра.
        let (outer, normal) = self.group();
        let opacity = outer.filter(|_| mask.is_none()).map(|value| value * alpha);
        self.alpha
            .push((opacity, normal && blend == BlendMode::Normal));
    }
    fn pop_transparency_group(&mut self) {
        self.alpha.pop();
    }
    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        if self.result.is_some() {
            self.composite = true;
            return;
        }
        if !matches!(self.target, Target::Stamp(_)) {
            // Тот же отбор видимых объектов и тот же порядок, что при открытии.
            let shape = Rect::new(
                0.0,
                0.0,
                f64::from(image.width()),
                f64::from(image.height()),
            );
            if let Target::Page(index, _) = self.target {
                let number = self.collector.images.len();
                if !self.collector.image(props.transform, shape) || number != index {
                    return;
                }
            } else {
                let b = props.transform.transform_rect_bbox(shape);
                if [b.x0, b.y0, b.x1 - self.area.x1, b.y1 - self.area.y1]
                    .iter()
                    .any(|v| !v.is_finite() || v.abs() > 0.05)
                {
                    self.result = Some(Err(PdfError::Picture(Phrase::new(
                        "растр выходит за границы листа, обработайте скан до обрезки",
                        "the raster exceeds page bounds, process the scan before cropping",
                    ))));
                    return;
                }
            }
        }
        let size = (self.area.width() as f32, self.area.height() as f32);
        let turn = turned(Affine::IDENTITY, size, self.turns);
        let (opacity, normal) = self.group();
        let copying = matches!(self.target, Target::Page(_, Mode::Clipboard | Mode::Cut));
        let window = self
            .clip()
            .filter(|_| {
                (self.project || copying)
                    && normal
                    && props.soft_mask.is_none()
                    && props.blend_mode == BlendMode::Normal
            })
            .map(|clip| project::Window {
                prefer_original: copying,
                page: turn.transform_rect_bbox(self.area),
                clip: turn.transform_rect_bbox(clip),
            });
        self.result = Some(opacity.ok_or_else(unavailable).and_then(|alpha| {
            // При копировании нельзя достраивать вырезку по её рамке:
            // это раскроет пиксели, спрятанные произвольным контуром.
            if copying {
                let bounds = window.as_ref().ok_or_else(unavailable)?;
                // Вырезание удаляет весь объект. Для перенесённого изображения
                // вырезка исходного потока может отличаться от новой.
                if !self.project {
                    let shape =
                        Rect::new(0., 0., f64::from(image.width()), f64::from(image.height()));
                    let matrix = turn * props.transform;
                    let full = matrix.transform_rect_bbox(shape);
                    if full.intersect(bounds.clip) != full || is_angled(matrix) {
                        return Err(unavailable());
                    }
                }
            }
            let alpha = match self.target {
                Target::Page(_, Mode::Replacement) if alpha <= 0. => return Err(unavailable()),
                Target::Page(_, Mode::Replacement) => 1.,
                _ => alpha,
            };
            // У замены свои пиксели и ориентация, но прежнее окружение оператора Do.
            if let Some(picture) = self.replacement {
                return pixels::picture(picture, self.turns, alpha);
            }
            pixels::decode(image, turn * props.transform, alpha, window)
        }));
    }
}
