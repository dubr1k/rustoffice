//! Миниатюры образцов и макетов: они заменяют слайды, пока правят образец.

use egui::{Align2, Popup, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextStyle, Ui, pos2, vec2};
use ro_i18n::{Language, tr};
use ro_slides::{PageKind, Presentation, SlideId, SlidesSession};
use ro_view_kit::Kit;

use super::{GAP, StripShown};
use crate::paint::{Artist, slide_points};
use crate::view::SlidesView;

/// Отступ макета под своим образцом.
const INDENT: f32 = 16.0;
/// Строка с названием под миниатюрой.
const NAME: f32 = 20.0;

/// Название образца или макета для подписи и программ чтения с экрана.
pub(crate) fn page_name(deck: &Presentation, page: SlideId, language: Language) -> String {
    match page.kind() {
        PageKind::Slide => String::new(),
        PageKind::Master(at) => {
            let number = at + 1;
            let theme = deck.masters.get(at);
            let theme = theme.map_or("", |master| master.theme.name.as_str());
            match theme {
                "" => tr!(language, "Образец {number}", "Master {number}"),
                name => tr!(
                    language,
                    "Образец {number}: {name}",
                    "Master {number}: {name}"
                ),
            }
        }
        PageKind::Layout(at) => {
            let layout = deck.layouts.get(at.0 as usize);
            layout.map_or(String::new(), |layout| layout.name.clone())
        }
    }
}

impl SlidesView {
    pub(super) fn page_strip<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &SlidesSession,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        menu: &mut dyn FnMut(&mut Ui),
    ) -> StripShown {
        let deck = session.model();
        let (width, height) = slide_points(deck);
        let free = (ui.available_width() - GAP).max(40.0);
        let pages = deck.pages();
        let chosen = session.selection().slide;
        let mut places = Vec::with_capacity(pages.len());
        let mut top = GAP / 2.0;
        for page in pages {
            let left = match page.kind() {
                PageKind::Layout(_) => INDENT,
                _ => 0.0,
            };
            let scale = (free - left) / width;
            let size = vec2(free - left, height * scale);
            places.push((page, Rect::from_min_size(pos2(left, top), size), scale));
            top += size.y + NAME + GAP;
        }
        let mut picked = None;
        let area = ScrollArea::vertical().id_salt("masters").auto_shrink(false);
        area.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(vec2(free, top));
            let corner = ui.min_rect().min.to_vec2();
            for (page, place, scale) in &places {
                if place.bottom() + NAME < viewport.top() || place.top() > viewport.bottom() {
                    continue;
                }
                let rect = place.translate(corner);
                let response = self.page_tile(ui, kit, session, *page, rect, *scale, resource);
                if response.clicked() || response.secondary_clicked() {
                    picked = Some(*page);
                }
                Popup::context_menu(&response).show(|ui| menu(ui));
            }
            let current = places.iter().find(|(page, ..)| *page == chosen);
            if let Some((page, place, scale)) = current {
                let seen = Some((*page, *scale, place.top()));
                if self.seen_thumbnail != seen {
                    self.seen_thumbnail = seen;
                    ui.scroll_to_rect(place.translate(corner).expand(GAP), None);
                }
            }
        });
        StripShown {
            picked,
            ..StripShown::default()
        }
    }

    #[expect(clippy::too_many_arguments, reason = "одна миниатюра целиком")]
    fn page_tile<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &SlidesSession,
        page: SlideId,
        rect: Rect,
        scale: f32,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> egui::Response {
        let deck = session.model();
        let id = ui.scope_id().with(("page", page.0));
        let whole = rect.with_max_y(rect.bottom() + NAME);
        let response = ui.interact(whole, id, Sense::click());
        let is_current = session.selection().slide == page;
        let (language, colors) = (kit.language, kit.colors);
        let name = page_name(deck, page, language);
        response.widget_info(|| {
            let label = match page.kind() {
                PageKind::Layout(_) => tr!(language, "Макет «{name}»", "Layout \"{name}\""),
                _ => name.clone(),
            };
            egui::WidgetInfo::labeled(egui::accesskit::Role::ListBoxOption, true, label)
        });
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_selected(is_current));
        if let Ok(slide) = deck.slide(page) {
            Artist {
                ctx: &ui.ctx().clone(),
                painter: ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())),
                fonts: &mut kit.fonts,
                pictures: &mut self.pictures,
                vectors: &mut self.vectors,
                resource,
                deck,
                language,
                origin: rect.min,
                scale,
                is_editing: false,
                proof: None,
                flat: None,
                pose: None,
                opacity: 1.0,
                paper: 1.0,
            }
            .slide(deck, slide);
        }
        let (line, color) = match is_current {
            true => (2.5, colors.accent),
            false => (1.0, colors.border),
        };
        let painter = ui.painter();
        painter.rect_stroke(rect, 2.0, Stroke::new(line, color), StrokeKind::Outside);
        if response.has_focus() {
            let ring = Stroke::new(2.0, colors.focus);
            painter.rect_stroke(rect.expand(4.0), 3.0, ring, StrokeKind::Outside);
        }
        let color = if is_current { colors.text } else { colors.weak };
        let font = TextStyle::Small.resolve(ui.style());
        let caption = Rect::from_min_max(rect.left_bottom(), whole.max);
        painter
            .with_clip_rect(caption.intersect(ui.clip_rect()))
            .text(
                caption.left_center(),
                Align2::LEFT_CENTER,
                &name,
                font,
                color,
            );
        response.on_hover_text(name)
    }
}
