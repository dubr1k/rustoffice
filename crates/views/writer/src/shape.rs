//! Абзац документа в виде задания на вёрстку. Число символов в задании и в
//! абзаце одинаково, поэтому положение каретки переводится без таблиц.

use egui::text::{LayoutJob, TextFormat as Glyphs, TextWrapping};
use egui::{Align, Color32, Context, FontId, Stroke};
use ro_equations_view::Drawing;
use ro_view_kit::{Fonts, GAP, gap, rgb};
use ro_writer::{
    Alignment, Document, ImageWrap, InlineObject, LineSpacing, OBJECT, ObjectKind, Paragraph,
    ParagraphFormat, RevisionKind, TabLeader, TextFormat,
};

use crate::tabs::{Fill, Part, Tabs};

/// Кегль Word, если его не задали ни стиль, ни настройки документа.
const DEFAULT_HALF_POINTS: u16 = 20;
/// Доля кегля для номера сноски.
pub(crate) const RAISED: f32 = 0.65;

const LINK: Color32 = Color32::from_rgb(0x1F, 0x5F, 0xC4);
pub(crate) const INSERTED: Color32 = Color32::from_rgb(0x1E, 0x7A, 0x45);
pub(crate) const DELETED: Color32 = Color32::from_rgb(0xB3, 0x26, 0x1E);

pub(crate) struct Shaper<'a> {
    pub ctx: &'a Context,
    pub fonts: &'a mut Fonts,
    pub document: &'a Document,
    /// Точек экрана в пункте документа.
    pub scale: f32,
}

/// Готовое к вёрстке задание.
pub(crate) struct Shaped {
    pub job: LayoutJob,
    /// Номера символов, вместо которых рисуются объекты.
    pub objects: Vec<usize>,
    /// Знаки табуляции с заполнителем или подчёркиванием.
    pub fills: Vec<Fill>,
}

/// Двадцатые доли пункта в точках экрана.
pub(crate) fn twips(value: i32, scale: f32) -> f32 {
    value as f32 / 20.0 * scale
}

impl Shaper<'_> {
    pub fn glyphs(&mut self, format: &TextFormat, line: Option<LineSpacing>) -> Glyphs {
        let half = format.half_points.unwrap_or(DEFAULT_HALF_POINTS);
        let size = f32::from(half) / 2.0 * self.scale;
        let (bold, italic) = (format.bold == Some(true), format.italic == Some(true));
        let name = format.font.as_deref().or(Some("serif"));
        let face = self.fonts.face(self.ctx, name, bold, italic);
        let font_id = FontId::new(size, face.family);
        let mut color = format.color.map_or(Color32::BLACK, rgb);
        let thin = Stroke::new((size / 14.0).max(1.0), color);
        let mut glyphs = Glyphs {
            italics: face.slant,
            coords: face.coords,
            ..Glyphs::simple(font_id.clone(), color)
        };
        if format.underline == Some(true) {
            glyphs.underline = thin;
        }
        if format.strike == Some(true) {
            glyphs.strikethrough = thin;
        }
        if format.link.is_some() {
            color = LINK;
            glyphs.underline = Stroke::new(thin.width, color);
        }
        if let Some(mark) = &format.revision {
            let stroke;
            (color, stroke) = match mark.kind {
                RevisionKind::Inserted => (INSERTED, &mut glyphs.underline),
                RevisionKind::Deleted => (DELETED, &mut glyphs.strikethrough),
            };
            *stroke = Stroke::new(thin.width, color);
        }
        glyphs.color = color;
        let natural = || self.ctx.fonts_mut(|fonts| fonts.row_height(&font_id));
        glyphs.line_height = match line {
            None | Some(LineSpacing::Multiple(240)) => None,
            Some(LineSpacing::Exact(value)) => Some(twips(value, self.scale)),
            Some(LineSpacing::AtLeast(value)) => Some(natural().max(twips(value, self.scale))),
            Some(LineSpacing::Multiple(value)) => Some(natural() * value as f32 / 240.0),
        };
        glyphs
    }

    /// Задание для абзаца, места объектов и табуляции.
    pub fn paragraph(&mut self, paragraph: &Paragraph, width: f32) -> Shaped {
        let is_wrapped = crate::wrapping::exclusion(paragraph, width, self.scale).is_some();
        self.shaped(paragraph, width, is_wrapped)
    }

    /// То же рядом с рисунком: строки короче на `inset`. Свой рисунок абзаца
    /// места в строке не занимает.
    pub fn beside(&mut self, paragraph: &Paragraph, width: f32, inset: f32) -> Shaped {
        let is_wrapped = crate::wrapping::exclusion(paragraph, width, self.scale).is_some();
        self.shaped(paragraph, width - inset, is_wrapped)
    }

    fn shaped(&mut self, paragraph: &Paragraph, width: f32, is_wrapped: bool) -> Shaped {
        let format = self.document.paragraph_format(paragraph);
        let mut job = LayoutJob {
            wrap: TextWrapping {
                max_width: width,
                ..TextWrapping::default()
            },
            keep_trailing_whitespace: true,
            round_output_to_gui: false,
            ..LayoutJob::default()
        };
        // Формула отдельной строкой стоит по-своему, пока рядом нет текста.
        let own = match paragraph.content.objects() {
            [only] if paragraph.len() == OBJECT.len_utf8() => only.block,
            _ => None,
        };
        align(&mut job, own.or(format.alignment));
        let (parts, objects) = self.parts(paragraph, &format, (width, is_wrapped));
        let is_list = paragraph.list.is_some();
        let hanging = !is_list && format.indent_first.is_some_and(|n| n < 0);
        let step = self.document.tab_step;
        let mut tabs = Tabs::new(self.ctx, &format, is_list, step, width, self.scale);
        let mut fills = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            // После ручного разрыва egui начинает новый абзац. В DOCX это
            // продолжение с прежним отступом.
            let lead = |job: &LayoutJob| match hanging && job.text.ends_with('\n') {
                true => -twips(format.indent_first.unwrap_or(0), self.scale),
                false => 0.0,
            };
            match part {
                Part::Text(text, glyphs) => {
                    for line in text.split_inclusive('\n') {
                        let lead = lead(&job);
                        job.append(line, lead, glyphs.clone());
                    }
                }
                Part::Tab(glyphs) => {
                    let (space, leader) = tabs.place(&job, &parts[index + 1..], glyphs);
                    if leader != TabLeader::None || glyphs.underline != Stroke::NONE {
                        fills.push(Fill {
                            symbol: job.text.chars().count(),
                            leader,
                            glyphs: glyphs.clone(),
                        });
                    }
                    let lead = lead(&job);
                    job.append("\t", lead, space);
                }
            }
        }
        if job.sections.is_empty() {
            let mark = self.document.text_format(paragraph, &Default::default());
            let glyphs = self.glyphs(&mark, format.line);
            job.append("", 0.0, glyphs);
        }
        self.indent(&mut job, paragraph, &format);
        // Ось формулы проходит через середину букв, поэтому рядом с ней текст
        // стоит посередине строки, а не у нижнего края.
        let mut equations = paragraph.content.objects().iter();
        if equations.any(|object| object.equation.is_some()) {
            for section in &mut job.sections {
                section.format.valign = Align::Center;
            }
        }
        Shaped {
            job,
            objects,
            fills,
        }
    }

    /// Текст, объекты и знаки табуляции по порядку. Рядом номера символов,
    /// вместо которых рисуются объекты.
    fn parts<'p>(
        &mut self,
        paragraph: &'p Paragraph,
        format: &ParagraphFormat,
        (width, is_wrapped): (f32, bool),
    ) -> (Vec<Part<'p>>, Vec<usize>) {
        let mut objects = paragraph.content.objects().iter();
        let (mut parts, mut places) = (Vec::new(), Vec::new());
        let (mut offset, mut count) = (0, 0);
        for run in paragraph.content.runs() {
            let text = &paragraph.text()[offset..offset + run.len];
            offset += run.len;
            let effective = self.document.text_format(paragraph, &run.format);
            let glyphs = self.glyphs(&effective, format.line);
            for (index, piece) in text.split(OBJECT).enumerate() {
                if index > 0
                    && let Some(object) = objects.next()
                {
                    places.push(count);
                    count += 1;
                    let (symbol, space) = if is_wrapped {
                        let height = glyphs.line_height.unwrap_or(glyphs.font_id.size);
                        (GAP, gap(self.ctx, 1., height))
                    } else {
                        self.object((paragraph, object), &glyphs, width)
                    };
                    parts.push(Part::Text(symbol, space));
                }
                for (index, words) in piece.split('\t').enumerate() {
                    if index > 0 {
                        parts.push(Part::Tab(glyphs.clone()));
                        count += 1;
                    }
                    if !words.is_empty() {
                        parts.push(Part::Text(words, glyphs.clone()));
                        count += words.chars().count();
                    }
                }
            }
        }
        (parts, places)
    }

    fn indent(&self, job: &mut LayoutJob, paragraph: &Paragraph, format: &ParagraphFormat) {
        // Номер пункта стоит в выступе, поэтому текст начинается ровно с отступа.
        if paragraph.list.is_some() {
            return;
        }
        let first = twips(format.indent_first.unwrap_or(0), self.scale);
        if let Some(section) = job.sections.first_mut() {
            section.leading_space = first.max(0.0);
        }
        if first < 0.0 {
            for section in &mut job.sections {
                section.wrap_indent = -first;
            }
        }
    }

    /// Объект занимает в тексте место одного символа.
    fn object(
        &mut self,
        (paragraph, object): (&Paragraph, &InlineObject),
        glyphs: &Glyphs,
        width: f32,
    ) -> (&'static str, Glyphs) {
        if object.kind == ObjectKind::PageBreak {
            return ("\n", glyphs.clone());
        }
        let space = match self.equation((paragraph, object), glyphs, width) {
            Some(drawing) => ro_equations_view::room(self.ctx, &drawing, glyphs),
            None => {
                let (wide, high) = self.object_size(object, glyphs, width);
                gap(self.ctx, wide, high)
            }
        };
        (GAP, space)
    }

    /// Формула, уменьшенная до ширины строки, если она шире.
    pub fn equation(
        &mut self,
        (paragraph, object): (&Paragraph, &InlineObject),
        glyphs: &Glyphs,
        width: f32,
    ) -> Option<Drawing> {
        let equation = object.equation.as_ref()?;
        let is_display = paragraph.content.own_line(object).is_some();
        let fonts = &mut *self.fonts;
        let drawing = ro_equations_view::fit(self.ctx, fonts, equation, glyphs, is_display, width);
        Some(drawing)
    }

    fn object_size(&self, object: &InlineObject, glyphs: &Glyphs, width: f32) -> (f32, f32) {
        // Свободный объект места в строке не занимает.
        if matches!(object.image_wrap, Some(ImageWrap::Free(_))) && object.size.is_some() {
            let height = glyphs.line_height.unwrap_or(glyphs.font_id.size);
            return (0.5, height);
        }
        if object.kind.is_framed() {
            let size = object.size.unwrap_or((96.0, 64.0));
            let (wide, high) = object.bounds(size);
            let (wide, high) = (wide * self.scale, high * self.scale);
            let shrink = (width / wide.max(1.0)).min(1.0);
            return (wide * shrink, (high * shrink).max(1.0));
        }
        let line = || {
            self.ctx
                .fonts_mut(|fonts| fonts.row_height(&glyphs.font_id))
        };
        let height = glyphs.line_height.unwrap_or_else(line);
        // Граница оглавления и скрытое поле места не занимают.
        if object.label.is_empty() && object.kind == ObjectKind::Field {
            return (0.5, height);
        }
        let galley = self.label(object, glyphs, width);
        let height = match galley.rows.len() {
            0 | 1 => height,
            _ => galley.size().y,
        };
        (galley.size().x.max(2.0), height)
    }

    /// Надпись объекта: номер сноски, текст поля или название.
    pub fn label(
        &self,
        object: &InlineObject,
        glyphs: &Glyphs,
        width: f32,
    ) -> std::sync::Arc<egui::Galley> {
        let mut glyphs = glyphs.clone();
        if matches!(object.kind, ObjectKind::Footnote | ObjectKind::Endnote) {
            glyphs.font_id.size *= RAISED;
            glyphs.line_height = None;
        }
        let label = self.document.mark_label(object);
        let label = label.unwrap_or_else(|| object.label.replace('\n', " "));
        let mut job = LayoutJob::single_section(label, glyphs);
        // Результат поля — текст документа: он переносится, а не обрезается.
        job.wrap = match object.kind {
            ObjectKind::Field => TextWrapping::wrap_at_width(width),
            _ => TextWrapping::truncate_at_width(width),
        };
        self.ctx.fonts_mut(|fonts| fonts.layout_job(job))
    }
}

fn align(job: &mut LayoutJob, alignment: Option<Alignment>) {
    match alignment {
        Some(Alignment::Center) => job.halign = Align::Center,
        Some(Alignment::End) => job.halign = Align::Max,
        Some(Alignment::Justify) => job.justify = true,
        _ => {}
    }
}
