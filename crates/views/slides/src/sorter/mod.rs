//! Сортировщик: все слайды сеткой, сгруппированные по секциям.

mod collapse;
mod layout;

use egui::{
    Align2, CursorIcon, Key, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use ro_i18n::{Localize, tr};
use ro_slides::{EditError, Presentation, Selection, SlideId, SlidesSession, SlidesTransaction};
use ro_view_kit::{Input, Kit};

use crate::edge::scroll_near_edge;
use crate::paint::slide_points;
use crate::strip::number_margin;
use crate::view::{SlidesShown, SlidesView, commit, current, empty};
pub(crate) use collapse::Collapsed;
use layout::{GAP, HEADING, Layout, Slot};

/// Ширина миниатюры при масштабе 100 %.
const WIDTH: f32 = 210.0;

fn thumbnail_width(zoom: f32, room: f32, margin: f32) -> f32 {
    // Диапазон масштаба уже ограничен в set_sorter_zoom. В узком окне
    // оставляем место для номера и полей, чтобы слайд не обрезался.
    (WIDTH * zoom).min((room - margin - 2.0 * GAP).max(40.0))
}

#[derive(Default)]
pub(crate) struct Sorter {
    pub is_open: bool,
    previous: Option<(Layout, f32)>,
    pin: Option<(egui::Vec2, layout::Pin)>,
    /// Слайд, который ведут указателем.
    dragged: Option<SlideId>,
    /// Номер слайда, число столбцов и видимость миниатюры при прокрутке.
    seen: Option<(usize, usize, bool)>,
    rename: Option<Rename>,
    /// Секция, заголовок которой нажали последним.
    heading: Option<usize>,
    /// Забрать клавиатуру в следующем кадре: вид сменился.
    pub takes_focus: bool,
}

/// Название секции, которое сейчас набирают.
struct Rename {
    section: String,
    text: String,
    is_started: bool,
}

/// Что сделали с сеткой за кадр.
#[derive(Default)]
struct Actions {
    picked: Option<usize>,
    toggle: Option<usize>,
    is_opened: bool,
    is_closed: bool,
    edit: Option<Result<SlidesTransaction, EditError>>,
}

impl SlidesView {
    pub(crate) fn additionally_selected(&self, index: usize) -> bool {
        self.picks.contains(index)
    }

    /// В сетке «Выделить всё» охватывает только развёрнутые секции.
    pub fn select_visible_slides(&mut self, session: &mut SlidesSession) {
        if self.is_sorting() {
            self.collapsed.sync(session);
            self.picks.all(session, &self.collapsed);
        }
    }

    pub fn has_multiple_slides(&self) -> bool {
        self.picks.multiple()
    }

    /// Активная группа. После внешней правки индексы уже недействительны.
    pub fn picked_slides(
        &self,
        session: &SlidesSession,
    ) -> Option<&std::collections::BTreeSet<usize>> {
        self.picks.indices(session)
    }

    /// Вырезание после успешного копирования всей группы.
    pub fn remove_picked(&mut self, session: &mut SlidesSession) -> Result<(), EditError> {
        if self.picked_slides(session).is_some() {
            commit(session, self.picks.remove(session.model()), None)?;
            self.picks = Default::default();
        }
        Ok(())
    }

    pub fn is_sorting(&self) -> bool {
        self.sorter.is_open
    }

    /// Открывает сортировщик или возвращает к правке слайда.
    pub fn set_sorting(&mut self, is_open: bool, session: &mut SlidesSession) {
        self.sorter = Sorter {
            is_open,
            ..Sorter::default()
        };
        self.picks = Default::default();
        if is_open {
            self.leave_slide();
            let slide = current(session).map(|slide| slide.id);
            let slide = slide.and_then(|slide| match slide.is_page() {
                true => session.model().counterpart(slide),
                false => Some(slide),
            });
            if let Some(slide) = slide {
                session.select(Selection::slide(slide));
            }
        }
    }

    /// Секция, к заголовку которой относится контекстное меню.
    pub fn picked_section(&self) -> Option<usize> {
        self.sorter.heading
    }

    /// Начинает правку названия. Без номера берётся секция выбранного слайда.
    pub fn rename_section(&mut self, section: Option<usize>, session: &mut SlidesSession) {
        let deck = session.model();
        let slide = deck.index_of(session.selection().slide).unwrap_or(0);
        let section = section.or_else(|| deck.section_of(slide));
        let Some(known) = section.and_then(|section| deck.sections.get(section)) else {
            return;
        };
        let rename = Rename {
            section: known.id.clone(),
            text: known.name.clone(),
            is_started: false,
        };
        if !self.sorter.is_open {
            self.set_sorting(true, session);
        }
        self.sorter.rename = Some(rename);
    }

    /// Набирают ли сейчас название секции.
    pub fn is_renaming(&self) -> bool {
        self.sorter.rename.is_some()
    }

    pub(crate) fn sort<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut SlidesSession,
        zoom: f32,
        editable: bool,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> SlidesShown {
        let id = ui.scope_id().with("sorter");
        let (width, height) = slide_points(session.model());
        let count = session.model().slides.len();
        let margin = number_margin(ui, count);
        // Справа остаётся место для полосы прокрутки.
        let room = ui.max_rect().width() - ui.spacing().scroll.allocated_width();
        let side = thumbnail_width(zoom, room, margin);
        let scale = side / width;
        self.collapsed.sync(session);
        self.picks.sync(session);
        let sections = &session.model().sections;
        let counts = sections
            .iter()
            .map(|section| (section.count, self.collapsed.contains(section)));
        let size = vec2(side, height * scale);
        let layout = Layout::new(room, margin, size, count, counts);
        let slide = session.selection().slide;
        // Пока слайд на прежнем месте, не обходим презентацию в каждом кадре.
        let selected = self
            .sorter
            .seen
            .map(|(index, ..)| index)
            .filter(|&index| {
                session
                    .model()
                    .slides
                    .get(index)
                    .is_some_and(|s| s.id == slide)
            })
            .or_else(|| session.model().index_of(slide).ok());
        let group = selected.and_then(|index| layout.group(index));
        let folded = group.filter(|group| group.collapsed);
        let mut actions = Actions::default();
        let area = ScrollArea::vertical().id_salt(id).auto_shrink(false);
        let focus = ro_view_kit::zoom_focus(ui, ui.max_rect());
        // Между кадрами слайд может уйти в другой столбец. Пока указатель
        // неподвижен, сохраняем номер слайда, с которого начали жест.
        self.sorter.pin = focus.and_then(|at| {
            if let Some(pin) = self.sorter.pin.filter(|(point, _)| *point == at) {
                return Some(pin);
            }
            let (old, top) = self.sorter.previous.as_ref()?;
            Some((at, old.zoom_pin(*top, at.to_pos2())?))
        });
        let area = if let Some((_, pin)) = self.sorter.pin
            && let Some(y) = layout.zoom_scroll(pin)
        {
            area.vertical_scroll_offset(
                y.clamp(0., (layout.height - ui.available_height()).max(0.)),
            )
        } else {
            area
        };
        let shown = ro_view_kit::zoom_viewport(area, ui, focus.is_some(), |ui, viewport| {
            let field = vec2(room, layout.height.max(viewport.height()));
            ui.set_min_size(field);
            let corner = ui.min_rect().min;
            // Сетка лежит под миниатюрами: ей достаются клавиатура, свободное
            // место и перетаскивание, которое переживает прокрутку.
            let whole = Rect::from_min_size(corner, field);
            let mut response = ui.interact(whole, id, Sense::click_and_drag());
            if std::mem::take(&mut self.sorter.takes_focus) {
                response.request_focus();
            }
            Self::describe(
                &response,
                session.model(),
                kit,
                selected,
                folded.and_then(|group| group.section),
            );
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_multiselectable());
            if response.has_focus() {
                ro_view_kit::keep_keys(ui, id);
                // Нажатия при открытом меню принадлежат ему.
                let ready = !egui::Popup::is_any_open(ui.ctx()) && !self.is_renaming();
                let inputs = if ready {
                    if self.sorter.dragged.is_none() && collapse::space_pressed(ui) {
                        actions.toggle = group.and_then(|group| group.section);
                    }
                    ro_view_kit::read_input(ui)
                } else {
                    Vec::new()
                };
                for input in inputs {
                    self.sorter_key(
                        session,
                        &layout,
                        input,
                        viewport.height(),
                        editable,
                        &mut actions,
                    );
                }
            }
            if response.secondary_clicked() {
                self.sorter.heading = None;
            }
            let mut merged = response.clone();
            let visible = layout.groups_in(viewport.top(), viewport.bottom());
            // Поле с названием остаётся на месте и за краем: иначе прокрутка
            // отняла бы у него набранное.
            let renamed = self.renamed(session.model());
            let is_away = |at: &usize| !visible.iter().any(|group| group.section == Some(*at));
            let away = renamed.filter(is_away).map(|at| &layout.groups[at]);
            for group in away.into_iter().chain(visible) {
                if let Some(index) = group.section {
                    let top = corner + vec2(GAP, group.top);
                    let rect = Rect::from_min_size(top, vec2(room - 2.0 * GAP, HEADING));
                    if group.collapsed && selected.is_some_and(|at| group.slides.contains(&at)) {
                        let ring = Stroke::new(2.0, kit.colors.accent);
                        ui.painter()
                            .rect_stroke(rect, 3.0, ring, StrokeKind::Inside);
                    }
                    let heading =
                        self.heading(ui, kit, session, index, rect, editable, &mut actions);
                    merged = merged.union(heading);
                }
                for index in layout.slides_in(group, viewport.top(), viewport.bottom()) {
                    let rect = layout.rect(index).translate(corner.to_vec2());
                    let sense = Sense::click();
                    let thumbnail =
                        self.thumbnail(ui, kit, session, index, rect, scale, sense, resource);
                    if thumbnail.clicked() || thumbnail.secondary_clicked() {
                        let modifiers = ui.input(|input| input.modifiers);
                        let from = selected.filter(|_| folded.is_none()).unwrap_or(index);
                        let picks = &mut self.picks;
                        let mut lead = index;
                        if thumbnail.clicked() && modifiers.shift {
                            picks.range(layout.unfolded(), from, index);
                        } else if thumbnail.clicked() && (modifiers.command || modifiers.ctrl) {
                            lead = picks.toggle(from, index);
                        } else {
                            *picks = Default::default();
                        }
                        actions.picked = Some(lead);
                        self.sorter.heading = None;
                    }
                    actions.is_opened |=
                        thumbnail.double_clicked() && ui.input(|i| i.modifiers.is_none());
                    merged = merged.union(thumbnail);
                }
            }
            if session.model().slides.is_empty() && session.model().sections.is_empty() {
                empty(ui, kit, viewport.size(), corner);
            }
            if merged.clicked() || merged.secondary_clicked() || response.drag_started() {
                response.request_focus();
            }
            if editable {
                self.drag_slide(ui, kit, session, &response, &layout, &mut actions);
            }
            // К слайду, выбранному клавишей или командой, сетка прокручивается.
            let chosen = selected.map(|index| (index, layout.columns, folded.is_none()));
            if self.sorter.seen != chosen
                && let Some(index) = selected
            {
                self.sorter.seen = chosen;
                let rect = match folded {
                    Some(group) => {
                        Rect::from_min_size(pos2(GAP, group.top), vec2(room - 2.0 * GAP, HEADING))
                    }
                    None => layout.rect(index).expand2(vec2(0.0, HEADING)),
                };
                if focus.is_none() {
                    ui.scroll_to_rect(rect.translate(corner.to_vec2()), None);
                }
            }
            response = merged;
            response
        });
        self.sorter.previous = Some((layout, shown.state.clamped_offset().y));
        let error = self.finish(ui, session, actions);
        SlidesShown {
            response: shown.inner,
            error: error.err().map(|error| error.localize(kit.language)),
        }
    }

    /// Номер секции, название которой набирают. Секцию могла убрать отмена.
    fn renamed(&mut self, deck: &Presentation) -> Option<usize> {
        let rename = self.sorter.rename.as_ref()?;
        let mut known = deck.sections.iter();
        let found = known.position(|section| section.id == rename.section);
        if found.is_none() {
            self.sorter.rename = None;
        }
        found
    }

    /// Выполняет сделанное за кадр.
    fn finish(
        &mut self,
        ui: &Ui,
        session: &mut SlidesSession,
        actions: Actions,
    ) -> Result<(), EditError> {
        let picked = actions.picked.and_then(|at| session.model().slides.get(at));
        if let Some(slide) = picked.map(|slide| slide.id) {
            session.select(Selection::slide(slide));
            self.picks.remember(session, slide);
            ui.ctx().request_repaint();
        }
        if let Some(section) = actions
            .toggle
            .and_then(|index| session.model().sections.get(index))
        {
            self.picks = Default::default();
            self.collapsed.toggle(section);
            ui.ctx().request_repaint();
        }
        if let Some(edit) = actions.edit {
            commit(session, edit?, None)?;
            ui.ctx().request_repaint();
        }
        if actions.is_closed || actions.is_opened && current(session).is_some() {
            self.set_sorting(false, session);
            self.sorter.takes_focus = true;
            ui.ctx().request_repaint();
        }
        Ok(())
    }

    fn describe(
        response: &Response,
        deck: &Presentation,
        kit: &Kit,
        selected: Option<usize>,
        folded: Option<usize>,
    ) {
        let language = kit.language;
        response.widget_info(|| {
            let label = if let Some(index) = folded {
                let name = &deck.sections[index].name;
                tr!(
                    language,
                    "Сортировщик слайдов. Секция «{name}» свёрнута. Пробел раскрывает секцию.",
                    "Slide sorter. Section “{name}” collapsed. Press Space to expand."
                )
            } else {
                let number = selected.map_or(0, |index| index + 1);
                let title = selected
                    .map(|index| deck.slides[index].title())
                    .unwrap_or_default();
                tr!(
                    language,
                    "Сортировщик слайдов. Слайд {number}. {title}",
                    "Slide sorter. Slide {number}. {title}"
                )
            };
            egui::WidgetInfo::labeled(egui::accesskit::Role::ListBox, true, label)
        });
    }

    fn sorter_key(
        &mut self,
        session: &SlidesSession,
        layout: &Layout,
        input: Input,
        page: f32,
        editable: bool,
        actions: &mut Actions,
    ) {
        let deck = session.model();
        let slide = session.selection().slide;
        // Несколько нажатий одного кадра идут подряд.
        let index = actions.picked.or_else(|| deck.index_of(slide).ok());
        let folded = index
            .and_then(|at| layout.group(at))
            .filter(|group| group.collapsed);
        match input {
            Input::Escape if self.sorter.dragged.is_some() => self.sorter.dragged = None,
            Input::Escape if self.picks.multiple() => {
                self.picks = Default::default();
                actions.picked = index;
            }
            Input::Escape => actions.is_closed = true,
            Input::Enter { .. } if folded.is_some() => {
                actions.toggle = folded.and_then(|group| group.section);
            }
            Input::Enter { .. } => actions.is_opened = true,
            Input::Tab { back } => {
                if let Some(to) = index.and_then(|at| layout.next_section(at, back)) {
                    self.picks = Default::default();
                    actions.picked = Some(to);
                }
            }
            Input::Move { motion, extend } if !deck.slides.is_empty() => {
                let to = index.map_or(0, |index| layout.walk(index, motion, page));
                if extend {
                    self.picks.range(layout.unfolded(), index.unwrap_or(to), to);
                } else {
                    self.picks = Default::default();
                }
                actions.picked = Some(to);
            }
            Input::Delete { .. } | Input::Backspace { .. } if editable && folded.is_none() => {
                let chosen = index.and_then(|index| deck.slides.get(index));
                actions.edit = if self.picks.multiple() {
                    Some(Ok(self.picks.remove(deck)))
                } else {
                    chosen.map(|slide| deck.remove_slide(slide.id))
                };
                // Соседа выбирает сама правка.
                actions.picked = None;
            }
            _ => {}
        }
    }

    fn drag_slide(
        &mut self,
        ui: &Ui,
        kit: &Kit,
        session: &SlidesSession,
        response: &Response,
        layout: &Layout,
        actions: &mut Actions,
    ) {
        let deck = session.model();
        let corner = response.rect.min.to_vec2();
        if response.drag_started() {
            let from = ui.input(|input| input.pointer.press_origin());
            let index = from.and_then(|from| layout.slide_at(from - corner));
            if !index.is_some_and(|at| self.picks.multiple() && self.picks.contains(at)) {
                self.picks = Default::default();
                actions.picked = index.or(actions.picked);
            }
            self.sorter.dragged = index.map(|index| deck.slides[index].id);
        }
        let Some(slide) = self.sorter.dragged else {
            return;
        };
        let point = response.interact_pointer_pos();
        let slot = point.and_then(|point| layout.slot(point - corner));
        // Большую группу переносим только в момент отпускания кнопки.
        let group = self.picked_slides(session);
        if response.drag_stopped() {
            let copy = ui.input(|input| input.modifiers.command);
            actions.edit = slot.map(|slot| match group {
                Some(indices) => deck.transfer_slides(indices, slot.index, slot.section, copy),
                None => place(deck, slide, slot),
            });
            self.sorter.dragged = None;
            return;
        }
        if !response.dragged() {
            self.sorter.dragged = None;
            return;
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(slot) = slot {
            let from = slot.at + corner;
            let line = Stroke::new(3.0, kit.colors.accent);
            let sides = from.y..=from.y + layout.size.y;
            ui.painter().vline(from.x, sides, line);
        }
        if let Some(point) = point {
            scroll_near_edge(ui, point);
        }
    }

    #[expect(clippy::too_many_arguments, reason = "заголовок секции целиком")]
    fn heading(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &SlidesSession,
        index: usize,
        rect: Rect,
        editable: bool,
        actions: &mut Actions,
    ) -> Response {
        let deck = session.model();
        let section = &deck.sections[index];
        let (language, colors) = (kit.language, kit.colors);
        let id = ui.scope_id().with(("section", &section.id));
        let response = ui.interact(rect, id, Sense::click());
        let (number, name, count) = (index + 1, &section.name, section.count);
        response.widget_info(|| {
            let label = tr!(
                language,
                "Секция {number}. {name}, слайдов: {count}",
                "Section {number}. {name}, slides: {count}"
            );
            egui::WidgetInfo::labeled(egui::accesskit::Role::Heading, true, label)
        });
        if response.clicked() || response.secondary_clicked() {
            self.picks = Default::default();
            self.sorter.heading = Some(index);
            let first = deck.section_range(index).filter(|range| !range.is_empty());
            actions.picked = first.map(|range| range.start);
        }
        let line = Stroke::new(1.0, colors.border);
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 6.0, line);
        let is_renamed = |rename: &Rename| rename.section == section.id;
        if self.sorter.rename.as_ref().is_some_and(is_renamed) {
            self.name_field(ui, kit, deck, index, rect, actions);
            return response;
        }
        if response.double_clicked() && editable {
            self.sorter.rename = Some(Rename {
                section: section.id.clone(),
                text: name.clone(),
                is_started: false,
            });
        }
        if response.has_focus() {
            let ring = Stroke::new(2.0, colors.focus);
            ui.painter()
                .rect_stroke(rect, 3.0, ring, StrokeKind::Inside);
        }
        let total = ui.painter().text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            count,
            ro_view_kit::control_font(ui, 13.0),
            colors.weak,
        );
        let side = HEADING - 6.0;
        let response = if count > 0 {
            let place =
                Rect::from_center_size(rect.left_center() + vec2(side / 2., 0.), vec2(side, side));
            let button =
                collapse::button(ui, kit, section, place, self.collapsed.contains(section));
            if button.clicked() {
                actions.toggle = Some(index);
            } else if button.secondary_clicked() {
                self.sorter.heading = Some(index);
            }
            response.union(button)
        } else {
            response
        };
        let room = Rect::from_min_max(
            rect.min + vec2(side, 0.0),
            pos2(total.left() - 8.0, rect.bottom()),
        );
        let label = egui::Label::new(RichText::new(name).size(14.0).strong().color(colors.text));
        let builder = egui::UiBuilder::new()
            .max_rect(room)
            .layout(egui::Layout::left_to_right(egui::Align::Center));
        let mut child = ui.new_child(builder);
        child.add(label.truncate().selectable(false));
        response
    }

    /// Поле с названием. Текст входит в презентацию, когда поле теряет фокус,
    /// Escape его отбрасывает.
    fn name_field(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        deck: &Presentation,
        index: usize,
        rect: Rect,
        actions: &mut Actions,
    ) {
        let Some(rename) = &mut self.sorter.rename else {
            return;
        };
        let title = kit.language.pick("Название секции", "Section name");
        let id = ui.scope_id().with(("section name", &rename.section));
        let field = ro_view_kit::singleline(&mut rename.text).id(id);
        let width = rect.width().min(360.0);
        let place = Rect::from_center_size(
            rect.left_center() + vec2(width / 2., 0.),
            vec2(width, ui.spacing().interact_size.y),
        );
        let response = ui.put(place, field);
        let text = rename.text.clone();
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &text, &text, title);
            info.label = Some(title.to_owned());
            info
        });
        if !std::mem::replace(&mut rename.is_started, true) {
            response.request_focus();
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            );
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
            return;
        }
        if response.has_focus() {
            return;
        }
        self.sorter.rename = None;
        let (is_cancelled, is_entered) = ui.input(|input| {
            let pressed = |key| input.key_pressed(key);
            (pressed(Key::Escape), pressed(Key::Enter))
        });
        self.sorter.takes_focus = is_cancelled || is_entered;
        if !is_cancelled {
            actions.edit = Some(deck.rename_section(index, &text));
        }
    }
}

/// Правка, которая ставит слайд в промежуток.
fn place(deck: &Presentation, slide: SlideId, slot: Slot) -> Result<SlidesTransaction, EditError> {
    let from = deck.index_of(slide)?;
    let to = slot.index - usize::from(slot.index > from);
    match slot.section {
        Some(section) => deck.move_slide_into(slide, to, section),
        None => deck.move_slide(slide, to),
    }
}

#[test]
fn sorter_uses_the_entire_zoom_range_unless_the_window_is_narrow() {
    let width = |zoom| thumbnail_width(zoom, 1200., 20.);
    assert_eq!(width(0.25), 52.5);
    assert_eq!(width(0.5), 105.);
    assert_eq!(width(3.), 630.);
    assert_eq!(width(4.), 840.);
    assert_eq!(thumbnail_width(4., 420., 20.), 400. - 2. * GAP);
}
