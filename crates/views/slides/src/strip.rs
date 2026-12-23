//! Миниатюры слайдов в боковой панели.

mod pages;
mod rows;

use std::collections::BTreeSet;

use egui::{
    Align2, CursorIcon, Popup, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, TextStyle,
    Ui, vec2,
};
use ro_i18n::tr;
use ro_slides::{SlideId, SlidesSession};
use ro_view_kit::{Kit, people_dots};

use crate::edge::scroll_near_edge;
use crate::paint::{Artist, slide_points};
use crate::view::SlidesView;

pub(crate) use pages::page_name;

/// Расстояние от номера до миниатюры.
const NUMBER_GAP: f32 = 8.0;
const GAP: f32 = 12.0;

/// Что сделали с миниатюрами. Выполняет это окно.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StripShown {
    /// Слайд, который выбрали щелчком.
    pub picked: Option<SlideId>,
    /// Слайд, который перетащили, и его новый номер.
    pub moved: Option<(SlideId, usize)>,
    /// Группа, которую перетащили.
    pub transfer: Option<Transfer>,
}

/// Перенос или копирование группы слайдов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    /// Номера слайдов с нуля.
    pub slides: BTreeSet<usize>,
    /// Перед каким слайдом встанет группа.
    pub slot: usize,
    pub section: Option<usize>,
    pub is_copy: bool,
}

/// Ширина места для номера слайда.
pub(crate) fn number_margin(ui: &Ui, count: usize) -> f32 {
    let font = TextStyle::Body.resolve(ui.style());
    // В пропорциональном шрифте номер 88 может оказаться шире номера 111.
    let widest = ui.fonts_mut(|fonts| {
        ('0'..='9')
            .map(|c| fonts.glyph_width(&font, c))
            .fold(0.0, f32::max)
    });
    let digits = (count.max(1).ilog10() + 1) as f32;
    (widest.ceil() * digits + NUMBER_GAP).max(30.0)
}

impl SlidesView {
    /// Показывает миниатюры. `menu` рисует содержимое контекстного меню:
    /// команды знает окно.
    pub fn strip<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &SlidesSession,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
        editable: bool,
        menu: &mut dyn FnMut(&mut Ui),
    ) -> StripShown {
        if session.selection().slide.is_page() {
            return self.page_strip(ui, kit, session, resource, menu);
        }
        let (width, height) = slide_points(session.model());
        let count = session.model().slides.len();
        let margin = number_margin(ui, count);
        let free = (ui.available_width() - margin - GAP).max(40.0);
        let scale = free / width;
        let size = vec2(free, height * scale);
        let step = size.y + GAP;
        let rows = rows::Rows::new(session.model(), step);
        let current = session.model().index_of(session.selection().slide).ok();
        self.has_strip = true;
        self.picks.sync(session);
        // Пока слайд ведут, его миниатюра остаётся и за краем списка.
        let pulled = self.pulled.take().filter(|&at| at < count);
        let mut picked = None;
        let mut moved = None;
        let mut transfer = None;
        let area = ScrollArea::vertical().id_salt("slides").auto_shrink(false);
        area.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(vec2(margin + free, rows.top(count)));
            let corner = ui.min_rect().min;
            let first = rows.slot(viewport.top()).saturating_sub(1);
            let last = (rows.slot(viewport.bottom()) + 1).min(count);
            for (index, section) in session.model().sections.iter().enumerate() {
                let top = rows.heading(index);
                if top > viewport.bottom() {
                    break;
                }
                if top + rows::HEADING < viewport.top() {
                    continue;
                }
                let rect = Rect::from_min_size(
                    corner + vec2(0.0, top),
                    vec2(margin + free, rows::HEADING),
                );
                let line = Stroke::new(1.0, kit.colors.border);
                ui.painter().hline(rect.x_range(), rect.bottom(), line);
                let label = egui::RichText::new(&section.name)
                    .strong()
                    .color(kit.colors.text);
                let title = egui::Label::new(label).truncate().selectable(false);
                ui.put(rect, title).on_hover_text(&section.name);
            }
            let place = |index: usize| {
                let top = rows.top(index);
                Rect::from_min_size(corner + vec2(margin, top), size)
            };
            let away = pulled.filter(|at| !(first..last).contains(at));
            for index in (first..last).chain(away) {
                let (rect, sense) = (place(index), Sense::click_and_drag());
                let response =
                    self.thumbnail(ui, kit, session, index, rect, scale, sense, resource);
                let is_group = self.picks.multiple() && self.picks.contains(index);
                if response.clicked() || response.secondary_clicked() {
                    let modifiers = ui.input(|input| input.modifiers);
                    let from = current.unwrap_or(index);
                    let mut lead = index;
                    if response.clicked() && modifiers.shift {
                        self.picks.range(std::iter::once(0..count), from, index);
                    } else if response.clicked() && (modifiers.command || modifiers.ctrl) {
                        lead = self.picks.toggle(from, index);
                    } else {
                        self.picks = Default::default();
                    }
                    self.picks
                        .remember(session, session.model().slides[lead].id);
                    picked = Some(lead);
                } else if response.drag_started() && !is_group {
                    self.picks = Default::default();
                    picked = Some(index);
                }
                Popup::context_menu(&response).show(|ui| menu(ui));
                let pointer = response.interact_pointer_pos();
                if let Some(point) = pointer.filter(|_| editable) {
                    if response.dragged() {
                        self.pulled = Some(index);
                        scroll_near_edge(ui, point);
                    }
                    if is_group {
                        let slot = rows.place(point.y - corner.y);
                        if response.dragged() {
                            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                            let line = Stroke::new(3.0, kit.colors.accent);
                            let y = corner.y + rows.mark(slot);
                            ui.painter().hline(place(index).x_range(), y, line);
                        } else if response.drag_stopped() {
                            transfer = self.picks.indices(session).map(|slides| Transfer {
                                slides: slides.clone(),
                                slot: slot.0,
                                section: slot.1,
                                is_copy: ui.input(|input| input.modifiers.command),
                            });
                        }
                        continue;
                    }
                    // Слайд встаёт в ближайший промежуток между миниатюрами.
                    let slot = rows.slot(point.y - corner.y);
                    let to = if slot > index { slot - 1 } else { slot };
                    if response.dragged() && to != index {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        let y = corner.y + rows.top(slot) - GAP / 2.0;
                        let line = Stroke::new(3.0, kit.colors.accent);
                        ui.painter().hline(place(index).x_range(), y, line);
                    }
                    if response.drag_stopped() && to != index {
                        moved = Some((index, to));
                    }
                }
            }
            if let Some(index) = current {
                let chosen = (session.selection().slide, step, rows.top(index));
                if self.seen_thumbnail == Some(chosen) {
                    return;
                }
                self.seen_thumbnail = Some(chosen);
                let mut target = place(index).expand(GAP);
                if !session.model().sections.is_empty() {
                    target.min.y -= rows::HEADING;
                }
                ui.scroll_to_rect(target, None);
            }
        });
        let id = |index: usize| session.model().slides.get(index).map(|slide| slide.id);
        StripShown {
            picked: picked.and_then(id),
            moved: moved.and_then(|(index, to)| Some((id(index)?, to))),
            transfer,
        }
    }

    #[expect(clippy::too_many_arguments, reason = "одна миниатюра целиком")]
    pub(crate) fn thumbnail<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &SlidesSession,
        index: usize,
        rect: Rect,
        scale: f32,
        sense: Sense,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> Response {
        let slide = &session.model().slides[index];
        let id = ui.scope_id().with(("thumbnail", slide.id.0));
        let response = ui.interact(rect, id, sense);
        let is_current = session.selection().slide == slide.id || self.additionally_selected(index);
        let (language, colors) = (kit.language, kit.colors);
        let number = index + 1;
        response.widget_info(|| {
            let title = slide.title();
            let label = match slide.hidden {
                true => tr!(
                    language,
                    "Слайд {number}, скрыт. {title}",
                    "Slide {number}, hidden. {title}"
                ),
                false => tr!(
                    language,
                    "Слайд {number}. {title}",
                    "Slide {number}. {title}"
                ),
            };
            egui::WidgetInfo::labeled(egui::accesskit::Role::ListBoxOption, true, label)
        });
        // WidgetInfo::selected передаёт состояние переключателя. У элемента
        // списка экранный диктор читает отдельный признак выделения.
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_selected(is_current));
        Artist {
            ctx: &ui.ctx().clone(),
            painter: ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())),
            fonts: &mut kit.fonts,
            pictures: &mut self.pictures,
            vectors: &mut self.vectors,
            resource,
            deck: session.model(),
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
        .slide(session.model(), slide);
        let (line, color) = match is_current {
            true => (2.5, colors.accent),
            false => (1.0, colors.border),
        };
        let painter = ui.painter();
        if slide.hidden {
            painter.rect_filled(rect, 0.0, colors.panel.gamma_multiply(0.6));
        }
        painter.rect_stroke(rect, 2.0, Stroke::new(line, color), StrokeKind::Outside);
        people_dots(painter, rect.right_top(), self.people_on(slide.id));
        if response.has_focus() {
            let ring = Stroke::new(2.0, colors.focus);
            painter.rect_stroke(rect.expand(4.0), 3.0, ring, StrokeKind::Outside);
        }
        let at = rect.left_top() - vec2(NUMBER_GAP, -2.0);
        let color = if is_current { colors.text } else { colors.weak };
        let font = TextStyle::Body.resolve(ui.style());
        let place = painter.text(at, Align2::RIGHT_TOP, number, font, color);
        if slide.hidden {
            let ends = [place.left_bottom(), place.right_top()];
            painter.line_segment(ends, Stroke::new(1.5, color));
        }
        response
    }
}
