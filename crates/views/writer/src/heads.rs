//! Колонтитулы на страницах: высота, рисование, открытие для правки.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, FontId, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use ro_view_kit::Kit;
use ro_writer::{
    Band, BandPlace, Document, EditError, PageNumber, PageSetup, ParagraphId, Section, Selection,
    Story, WriterSession,
};

use crate::layout::Layout;
use crate::objects::Frame;
use crate::paint::Scene;
use crate::shape::{Shaper, twips};
use crate::view::{WriterView, commit};

/// Колонтитул в просмотре бледнее текста: его открывают отдельно.
const VEIL: Color32 = Color32::from_rgba_premultiplied(0x58, 0x58, 0x58, 0x58);

/// Высоты колонтитулов в двадцатых долях пункта. Считаются один раз, пока
/// содержимое, бумага и стили прежние.
pub(crate) type Heights = Vec<(Arc<Story>, PageSetup, u32)>;

/// Колонтитул, свёрстанный для своей страницы.
pub(crate) struct Head {
    document: Document,
    view: WriterView,
    height: f32,
}

/// По номеру листа и признаку нижнего.
pub(crate) type Heads = HashMap<(usize, bool), Head>;

/// Лист, на котором колонтитул помещается целиком.
fn sheet(page: PageSetup) -> PageSetup {
    PageSetup {
        height: 31_680,
        margin_top: 0,
        margin_bottom: 0,
        header: 0,
        footer: 0,
        ..page
    }
}

fn height(layout: &Layout) -> f32 {
    let bottoms = layout.bands.iter().map(|band| band.bottom);
    bottoms.fold(0.0, f32::max)
}

/// Раздел с полями, которых хватает его колонтитулам.
pub(crate) fn fitted(
    shaper: &mut Shaper<'_>,
    known: &mut Heights,
    end: Option<ParagraphId>,
) -> Section {
    let document = shaper.document;
    let section = document.section(end);
    let mut heights = [0; 2];
    let mut wanted = vec![0];
    wanted.extend(section.has_first.then_some(2));
    wanted.extend(document.has_even.then_some(4));
    for pair in wanted {
        for (side, height) in heights.iter_mut().enumerate() {
            let Some((_, band)) = document.band(end, pair + side) else {
                continue;
            };
            if !band.is_protected {
                *height = measure(shaper, known, band, sheet(section.page)).max(*height);
            }
        }
    }
    Section {
        page: section.page_around(heights),
        ..section.clone()
    }
}

fn measure(shaper: &mut Shaper<'_>, known: &mut Heights, band: &Band, page: PageSetup) -> u32 {
    let mut found = known.iter();
    let found = found.find(|(story, of, _)| *of == page && Arc::ptr_eq(story, &band.story));
    if let Some((_, _, height)) = found {
        return *height;
    }
    let document = shaper.document.band_document(band, page);
    let mut layout = Layout::default();
    layout.update(&mut Shaper {
        ctx: shaper.ctx,
        fonts: shaper.fonts,
        document: &document,
        scale: shaper.scale,
    });
    let height = (height(&layout) * 20.0 / shaper.scale).ceil() as u32;
    known.push((Arc::clone(&band.story), page, height));
    height
}

impl Scene<'_, '_> {
    /// Рисует колонтитулы листа поверх полей.
    pub fn heads(&mut self, ui: &Ui, kit: &mut Kit, page: usize, paper: Rect) {
        let folio = self.view.layout.folios[page];
        let count = self.view.layout.pages.len();
        let setup = self.document.section(folio.section).page;
        for is_footer in [false, true] {
            let index = self
                .document
                .band_of_page(folio.is_first, folio.number, is_footer);
            let Some((_, band)) = self.document.band(folio.section, index) else {
                continue;
            };
            if band.is_protected {
                continue;
            }
            let key = (page, is_footer);
            let mut head = self.view.heads.remove(&key).unwrap_or_else(|| {
                let mut document = self.document.band_document(band, sheet(setup));
                document.number_pages(folio.number, count);
                let mut view = WriterView::default();
                view.layout.update(&mut Shaper {
                    ctx: ui.ctx(),
                    fonts: &mut kit.fonts,
                    document: &document,
                    scale: self.scale,
                });
                let height = height(&view.layout);
                Head {
                    document,
                    view,
                    height,
                }
            });
            let top = match is_footer {
                false => paper.top() + twips(setup.header as i32, self.scale),
                true => paper.bottom() - twips(setup.footer as i32, self.scale) - head.height,
            };
            let place = Rect::from_min_max(pos2(paper.left(), top), paper.max);
            // Рисунки живут дольше вёрстки, иначе они мигали бы при наборе.
            std::mem::swap(&mut head.view.pictures, &mut self.view.pictures);
            let vectors = &mut head.view.objects.vectors;
            std::mem::swap(vectors, &mut self.view.objects.vectors);
            head.view.formatting_marks = self.view.formatting_marks;
            let sheet = self.view.layout.pages[page].sheet;
            let mut scene = Scene {
                discussions: Default::default(),
                view: &mut head.view,
                document: &head.document,
                selection: Selection::default(),
                origin: self.origin,
                canvas: self.canvas,
                scale: self.scale,
                resource: self.resource,
                has_focus: false,
                editable: false,
                is_proofed: self.is_proofed,
                edge: Some(Frame {
                    paper,
                    margins: [sheet.left, sheet.top, sheet.right, sheet.bottom],
                }),
            };
            scene.page(ui, kit, 0, place);
            std::mem::swap(&mut head.view.pictures, &mut self.view.pictures);
            let vectors = &mut head.view.objects.vectors;
            std::mem::swap(vectors, &mut self.view.objects.vectors);
            if self.editable {
                let size = vec2(paper.width(), head.height);
                let veil = Rect::from_min_size(place.min, size).intersect(paper);
                ui.painter().rect_filled(veil, 0.0, VEIL);
            }
            self.view.heads.insert(key, head);
        }
    }

    /// Граница открытого колонтитула и его название.
    pub fn open_edge(&self, ui: &Ui, kit: &Kit, place: BandPlace, paper: Rect) {
        let Some(paper_top) = self.view.layout.pages.first().map(|page| page.sheet.top) else {
            return;
        };
        let gap = 6.0 * self.scale;
        let is_footer = place.index % 2 == 1;
        let y = match is_footer {
            true => paper.top() + paper_top - gap,
            false => paper.top() + height(&self.view.layout) + gap,
        };
        let line = Stroke::new(1.0, kit.colors.focus);
        let ends = [pos2(paper.left(), y), pos2(paper.right(), y)];
        let painter = ui.painter().with_clip_rect(paper.intersect(ui.clip_rect()));
        painter.extend(Shape::dashed_line(&ends, line, 6.0, 4.0));
        let title = Band::title(place.index).get(kit.language);
        let font = FontId::proportional(11.0);
        let galley = painter.layout_no_wrap(title.to_owned(), font, kit.colors.focus);
        let y = match is_footer {
            true => y - galley.size().y - 2.0,
            false => y + 2.0,
        };
        painter.galley(pos2(paper.left() + 8.0, y), galley, kit.colors.focus);
    }
}

impl WriterView {
    /// Двойной щелчок по полю листа открывает колонтитул, по тексту —
    /// закрывает. `None` — щелчок относится к самому тексту.
    pub(crate) fn switch_band(
        &mut self,
        session: &mut WriterSession,
        point: Vec2,
        canvas: Vec2,
    ) -> Option<Result<(), EditError>> {
        let page = self.layout.page_at(point.y);
        let sheet = self.layout.pages.get(page)?.sheet;
        let local = point - self.page_corner(page, canvas);
        let model = session.model();
        let result = match model.open_band() {
            Some(place) => {
                let gap = 24.0;
                let is_outside = match place.index % 2 {
                    0 => page > 0 || local.y > height(&self.layout) + gap,
                    _ => page == 0 && local.y < sheet.top - gap,
                };
                if !is_outside {
                    return None;
                }
                ro_writer::close_band(session);
                Ok(())
            }
            None => {
                let is_footer = local.y > sheet.height - sheet.bottom;
                let is_inside = (0.0..=sheet.width).contains(&local.x)
                    && (0.0..=sheet.height).contains(&local.y);
                if !is_inside || !is_footer && local.y >= sheet.top {
                    return None;
                }
                let folio = *self.layout.folios.get(page)?;
                let index = model.band_of_page(folio.is_first, folio.number, is_footer);
                let place = model.band_place(folio.section, index);
                ro_writer::open_band(session, place)
            }
        };
        self.leave();
        Some(result)
    }

    /// Прежние серия набора и место прокрутки относятся к другому тексту.
    pub(crate) fn leave(&mut self) {
        self.settle();
        self.cancel_composition();
        self.goal = None;
        self.seen = None;
    }

    /// Полоса над открытым колонтитулом.
    pub(crate) fn band_bar(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut WriterSession,
        id: egui::Id,
    ) -> Result<(), EditError> {
        let Some(place) = session.model().open_band() else {
            return Ok(());
        };
        let language = kit.language;
        let mut result = Ok(());
        let bar = egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(8, 4));
        bar.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(Band::title(place.index).get(language));
                let mut number = None;
                let page = language.pick("Номер страницы", "Page number");
                if ui.button(page).clicked() {
                    number = Some(PageNumber::Page);
                }
                let pages = language.pick("Число страниц", "Page count");
                if ui.button(pages).clicked() {
                    number = Some(PageNumber::Pages);
                }
                if let Some(number) = number {
                    let edit = session.model().insert_number(session.selection(), number);
                    result = edit.and_then(|edit| commit(session, edit, None));
                    self.settle();
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
                let close = language.pick("Закрыть колонтитул", "Close header or footer");
                if ui.button(close).on_hover_text("Esc").clicked() {
                    ro_writer::close_band(session);
                    self.leave();
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
            });
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_writer::{LayoutEdit, Position, WriterSession};

    #[test]
    fn a_tall_header_pushes_the_text_down_and_opens_by_double_click() {
        let mut session = WriterSession::new(Document::from_lines(["Текст"]));
        let at = Selection::caret(Position::new(ParagraphId(0), 0));
        let long = LayoutEdit::Band(0, ["Строка"; 12].join("\n"));
        let mut stage = ro_stage::Stage::new(900.0, 800.0);
        let mut kit = Kit::new(ro_i18n::Language::Russian);
        let mut view = WriterView::default();
        let mut top = |session: &mut WriterSession, view: &mut WriterView| {
            stage.frame(vec![], |ui| {
                view.show(ui, &mut kit, session, 1.0, true, &|_| None);
            });
            view.layout.placed[0].pieces[0].y
        };
        let before = top(&mut session, &mut view);
        let edit = session.model().layout_edit(&at, &long).unwrap();
        session.commit(edit).unwrap();
        assert!(top(&mut session, &mut view) > before + 20.0);
        let canvas = vec2(900.0, 1300.0);
        let corner = view.page_corner(0, canvas);
        let point = corner + vec2(100.0, 20.0);
        view.switch_band(&mut session, point, canvas)
            .unwrap()
            .unwrap();
        assert_eq!(session.model().paragraphs().len(), 12);
        top(&mut session, &mut view);
        let below = corner + vec2(100.0, 900.0);
        view.switch_band(&mut session, below, canvas)
            .unwrap()
            .unwrap();
        assert_eq!(session.model().open_band(), None);
    }
}
