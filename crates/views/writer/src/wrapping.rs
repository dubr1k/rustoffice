//! Один рисунок у края колонки. До нижнего края рисунка строки короче,
//! затем текст снова занимает всю ширину. Маркер объекта остаётся в тексте.
//! Отступы, выступы и номера пунктов рядом с рисунком сохраняются: сужается
//! вся колонка, а не только строки.
use egui::{Align, Context, Galley, Rect, pos2, text::LayoutJob, vec2};
use ro_writer::{ImageWrap, InlineObject, ObjectKind, Paragraph, Place};
use std::ops::Range;
use std::sync::Arc;

use crate::cuts::{self, Cut};

/// Промежуток между рисунком и текстом в пунктах.
const GAP: f32 = 6.;
/// Наименьшая ширина текста рядом с рисунком в пунктах.
const LEAST: f32 = 36.;

/// Занятый край колонки у первых строк абзаца.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Exclusion {
    pub is_left: bool,
    /// Ширина вместе с промежутком до текста.
    pub inset: f32,
    /// Нижний край от верха абзаца.
    pub bottom: f32,
}

impl Exclusion {
    pub fn has_room(&self, width: f32, scale: f32) -> bool {
        width - self.inset >= LEAST * scale
    }
}

fn wrapped(p: &Paragraph) -> Option<(&InlineObject, bool)> {
    let [object] = p.content.objects() else {
        return None;
    };
    if p.place != Place::Body {
        return None;
    }
    match object.image_wrap? {
        ImageWrap::Inline | ImageWrap::Free(_) => None,
        ImageWrap::Left => Some((object, true)),
        ImageWrap::Right => Some((object, false)),
    }
}

/// Рисунок у края колонки. `width` — ширина строк абзаца. Если сбоку нет места
/// даже для короткого слова, рисунок остаётся в строке.
pub(crate) fn exclusion(p: &Paragraph, width: f32, scale: f32) -> Option<Exclusion> {
    let (object, is_left) = wrapped(p)?;
    let (w, h) = object.bounds(object.size?);
    let exclusion = Exclusion {
        is_left,
        inset: (w + GAP) * scale,
        bottom: h * scale,
    };
    exclusion.has_room(width, scale).then_some(exclusion)
}

/// Место рисунка от начала строк абзаца. `start` — их отступ от края колонки
/// шириной `column`.
pub(crate) fn picture(own: Exclusion, start: f32, column: f32, scale: f32) -> Rect {
    let size = vec2(own.inset - GAP * scale, own.bottom);
    let x = if own.is_left { 0. } else { column - size.x };
    Rect::from_min_size(pos2(x - start, 0.), size)
}

/// Может ли абзац продолжить обтекание рисунка из предыдущего.
pub(crate) fn can_continue(p: &Paragraph) -> bool {
    let mut objects = p.content.objects().iter();
    wrapped(p).is_none() && objects.all(|object| object.kind != ObjectKind::PageBreak)
}

/// Делит абзац на части рядом с рисунком и под ним. `narrow` — задание того же
/// текста под суженную колонку.
pub(crate) fn split(
    ctx: &Context,
    job: &Arc<LayoutJob>,
    narrow: LayoutJob,
    exclusion: Exclusion,
) -> (Vec<Cut>, Arc<Galley>) {
    let narrow = Arc::new(narrow);
    let count = job.text.chars().count();
    let rows = cuts::rows(ctx, &narrow, &(0..count));
    let beside = rows
        .iter()
        .take_while(|row| row.rect().top() < exclusion.bottom);
    let symbols = beside.map(cuts::count).sum::<usize>().min(count);
    let mut parts = vec![Cut {
        symbols: 0..symbols,
        job: narrow,
        start: if exclusion.is_left {
            exclusion.inset
        } else {
            0.
        },
    }];
    if symbols < count {
        parts.push(Cut {
            symbols: symbols..count,
            job: Arc::clone(job),
            start: 0.,
        });
    }
    let galley = cuts::compose(ctx, job, &parts);
    (parts, galley)
}

/// Готовая вёрстка задания. Растягивает строки сама: egui теряет отступы.
pub(crate) fn shape(ctx: &Context, mut job: LayoutJob) -> Arc<Galley> {
    if !std::mem::take(&mut job.justify) {
        return ctx.fonts_mut(|fonts| fonts.layout_job(job));
    }
    let mut galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    let own = Arc::make_mut(&mut galley);
    crate::justify::stretch(own, own.job.wrap.max_width);
    own.mesh_bounds = bounds(own);
    // Страница рисуется по этому же заданию, поэтому признак остаётся в нём.
    Arc::make_mut(&mut own.job).justify = true;
    galley
}

/// Часть задания с середины абзаца. Смещения заданы в байтах UTF-8, и
/// оформление на границе не обрывается.
pub(crate) fn slice(job: &LayoutJob, range: Range<usize>) -> LayoutJob {
    let mut part = job.clone();
    part.text.clear();
    part.sections.clear();
    for section in &job.sections {
        let own = &section.byte_range;
        let (from, to) = (own.start.0.max(range.start), own.end.0.min(range.end));
        if from >= to {
            continue;
        }
        // Строка после переноса начинается с отступа продолжения.
        let lead = match (from == 0, part.sections.is_empty()) {
            (false, true) => section.wrap_indent,
            _ => section.leading_space,
        };
        part.append(&job.text[from..to], lead, section.format.clone());
        if let Some(last) = part.sections.last_mut() {
            last.wrap_indent = section.wrap_indent;
        }
    }
    if part.sections.is_empty() {
        let last = job.sections.last();
        let format = last.map(|section| section.format.clone());
        part.append("", 0.0, format.unwrap_or_default());
    }
    part
}

/// Пересчитывает рамку вёрстки, собранной из строк нескольких заданий.
pub(crate) fn enclose(g: &mut Galley, job: LayoutJob) {
    let width = job.wrap.max_width;
    let left = match job.halign {
        Align::Min => 0.,
        Align::Center => -width / 2.,
        Align::Max => -width,
    };
    let bottom = g.rows.last().map_or(0., |r| r.rect().bottom());
    g.rect = Rect::from_min_size(pos2(left, 0.), vec2(width, bottom));
    g.mesh_bounds = bounds(g);
    g.num_vertices = g.rows.iter().map(|r| r.visuals.mesh.vertices.len()).sum();
    g.num_indices = g.rows.iter().map(|r| r.visuals.mesh.indices.len()).sum();
    g.job = Arc::new(job);
}

fn bounds(galley: &Galley) -> Rect {
    galley.rows.iter().fold(Rect::NOTHING, |bounds, row| {
        bounds.union(row.visuals.mesh_bounds.translate(row.pos.to_vec2()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout::Layout, shape::Shaper};
    use ro_writer::{Document, Fragment, InlineObject, ObjectKind, ParagraphId};

    fn sample(mode: ImageWrap, stop: bool) -> Document {
        let mut first = Paragraph::new(ParagraphId(0), "Начало");
        let mut picture = InlineObject::new(ObjectKind::Image, "Рисунок");
        picture.size = Some((105., 110.));
        picture.image_wrap = Some(mode);
        first.content.push_object(picture, Default::default());
        let mut second = Paragraph::new(ParagraphId(1), "Продолжение");
        second.format.space_before = Some(120);
        let mut third = Paragraph::new(ParagraphId(2), &"Длинная строка ".repeat(100));
        third.format.page_break_before = Some(stop);
        Document::from_paragraphs(vec![first, second, third])
    }

    #[test]
    fn paragraphs_share_the_picture_and_release_the_space_after_edits() {
        let mut stage = ro_stage::Stage::new(900., 900.);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut view = crate::WriterView::default();
        for (mode, stop) in [
            (ImageWrap::Left, false),
            (ImageWrap::Right, false),
            (ImageWrap::Right, true),
            (ImageWrap::Inline, false),
        ] {
            let document = sample(mode, stop);
            stage.frame(vec![], |ui| {
                view.layout.update(&mut Shaper {
                    ctx: ui.ctx(),
                    fonts: &mut kit.fonts,
                    document: &document,
                    scale: 1.,
                })
            });
            let placed = &view.layout.placed;
            if mode == ImageWrap::Inline {
                assert!(placed.iter().all(|p| p.exclusion.is_none()));
                continue;
            }
            let anchor = &placed[0];
            let rect = anchor
                .picture
                .unwrap()
                .translate(vec2(anchor.x, anchor.pieces[0].y));
            let hit = view.nearest(&document, 0, rect.center().to_vec2()).unwrap();
            assert_eq!(hit.paragraph, ParagraphId(0));
            assert_eq!(hit.offset, "Начало".len());
            assert!(placed[1].picture.is_none());
            assert!(placed[1].exclusion.is_some());
            assert!(placed[1].pieces[0].y < rect.bottom());
            if stop {
                assert_eq!(placed[2].pieces[0].page, 1);
                assert!(placed[2].exclusion.is_none());
            } else {
                let p = &placed[2];
                let end = p.pieces[0].rows.end;
                assert!(end > 0 && end < p.galley.rows.len());
                for row in &p.galley.rows[..end] {
                    let text = row.rect().translate(vec2(p.anchor(), p.pieces[0].y));
                    assert!(!rect.intersects(text));
                }
                assert!(p.pieces[1].y >= rect.bottom());
                assert!(p.galley.rows[end].rect().left() < 1.);
                let point = vec2(
                    placed[1].anchor() + placed[1].galley.rows[0].rect().center().x,
                    placed[1].pieces[0].y + 2.,
                );
                assert_eq!(
                    view.nearest(&document, 0, point).unwrap().paragraph,
                    ParagraphId(1)
                );
            }
        }
    }

    #[test]
    fn indents_and_tabs_beside_a_picture_keep_their_distance_from_it() {
        let mut document = sample(ImageWrap::Left, false);
        let mut second = document.paragraphs()[1].clone();
        second.content = Fragment::plain("Отступ\tтабуляция", Default::default());
        second.format.indent_start = Some(720);
        second.format.indent_first = Some(-360);
        let rest = [
            &document.paragraphs()[0],
            &second,
            &document.paragraphs()[2],
        ];
        document = Document::from_paragraphs(rest.into_iter().cloned().collect());
        let mut stage = ro_stage::Stage::new(900., 900.);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &document,
                scale: 1.,
            })
        });
        let own = layout.placed[1].exclusion.unwrap();
        assert!(own.is_left && own.inset == 111.);
        assert_eq!(layout.placed[1].start, 18.);
        let row = &layout.placed[1].galley.rows[0];
        assert!((row.rect().left() - 111.).abs() < 1.);
        assert_eq!(layout.placed[1].fills.len(), 0);
        assert!(layout.placed[2].exclusion.is_some());
    }

    #[test]
    fn picture_excludes_text_until_its_bottom_at_each_zoom() {
        for mode in [ImageWrap::Left, ImageWrap::Right] {
            let mut p = Paragraph::new(ParagraphId(0), "");
            let mut image = InlineObject::new(ObjectKind::Image, "Рисунок");
            image.size = Some((105., 55.));
            image.image_wrap = Some(mode);
            p.content = Fragment::plain(&"Слово ".repeat(120), Default::default());
            p.content.push_object(image, Default::default());
            let document = Document::from_paragraphs(vec![p]);
            let mut stage = ro_stage::Stage::new(900., 900.);
            let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
            let mut result = Layout::default();
            for scale in [1., 1.5] {
                stage.frame(vec![], |ui| {
                    result.update(&mut Shaper {
                        ctx: ui.ctx(),
                        fonts: &mut kit.fonts,
                        document: &document,
                        scale,
                    })
                });
                let placed = &result.placed[0];
                let image = placed.picture.unwrap();
                let rows = &placed.galley.rows;
                let cut = rows
                    .iter()
                    .take_while(|r| r.rect().top() < image.bottom())
                    .count();
                assert!(cut >= 2 && cut < rows.len());
                for row in &rows[..cut] {
                    assert!(!row.rect().intersects(image));
                }
                assert!(rows[cut].rect().left() < 1.);
                assert!(rows[cut].rect().width() > placed.width - image.width());
                let chars: usize = rows
                    .iter()
                    .map(|r| r.char_count_including_newline().0)
                    .sum();
                assert_eq!(chars, document.paragraphs()[0].text().chars().count());
                assert_eq!(placed.pieces[0].rows, 0..cut);
            }
        }
    }
}
