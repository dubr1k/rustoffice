//! Заполнение полей прямо на странице. Каждое место поля — отдельный элемент
//! окна: до него доходит Tab, а программа чтения с экрана называет его.

use egui::accesskit::Role;
use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Key, Margin, Popup, PopupCloseBehavior, Rect,
    Response, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, vec2,
};
use ro_i18n::{Language, tr};
use ro_pdf::{Field, FieldId, FieldKind, PdfSession, Widget};
use ro_view_kit::Kit;

/// Новое значение поля.
pub type Filled = (FieldId, Vec<String>);

/// Подсветка мест, которые можно заполнить.
const TINT: Color32 = Color32::from_rgba_premultiplied(8, 21, 40, 44);
/// Пустое обязательное поле.
const REQUIRED: Color32 = Color32::from_rgb(0xC0, 0x39, 0x2B);

/// Набираемый текст. В документ он входит, когда поле теряет фокус.
struct Entry {
    field: FieldId,
    /// Страница и место на ней.
    place: (usize, usize),
    text: String,
    is_started: bool,
    /// Поле нарисовали в этом кадре.
    is_seen: bool,
}

#[derive(Default)]
pub(crate) struct Form {
    entry: Option<Entry>,
    /// Щелчок по другому полю отдаёт сразу два значения.
    filled: Vec<Filled>,
}

/// Страница на экране.
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub page: usize,
    pub area: Rect,
    pub scale: f32,
}

impl Spot {
    pub fn place(self, rect: &ro_pdf::Rect) -> Rect {
        let corner = self.area.min + vec2(rect.x, rect.y) * self.scale;
        Rect::from_min_size(corner, vec2(rect.width, rect.height) * self.scale)
    }
}

impl Form {
    /// Значения, набранные или выбранные в этом кадре.
    pub fn finish(&mut self, session: &PdfSession) -> Vec<Filled> {
        // Страницу прокрутили или удалили, поле больше не увидит потерю фокуса.
        let is_lost = self.entry.as_ref().is_some_and(|entry| !entry.is_seen);
        if is_lost {
            self.commit(session);
        }
        if let Some(entry) = &mut self.entry {
            entry.is_seen = false;
        }
        std::mem::take(&mut self.filled)
    }

    /// Отдаёт набранное. Неподходящий текст остаётся в поле, а причину
    /// покажет отказ самой правки.
    fn commit(&mut self, session: &PdfSession) {
        let Some(entry) = self.entry.take_if(|entry| {
            let field = session.model().field(entry.field);
            field.is_none_or(|field| field.accept(vec![entry.text.clone()]).is_ok())
                || !entry.is_seen
        }) else {
            let entry = self.entry.as_ref();
            let refused = entry.map(|entry| (entry.field, vec![entry.text.clone()]));
            self.filled.extend(refused);
            return;
        };
        let known = session.model().field(entry.field);
        if known.is_some_and(|field| field.text() != entry.text) {
            self.filled.push((entry.field, vec![entry.text]));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &Kit, session: &PdfSession, spot: Spot) {
        let model = session.model();
        let widgets = model.pages[spot.page].widgets.iter().enumerate();
        for (at, widget) in widgets.filter(|(_, widget)| widget.is_shown) {
            let Some(field) = model.field(widget.field) else {
                continue;
            };
            let rect = spot.place(&widget.rect);
            let id = ui.scope_id().with(("field", spot.page, at));
            if let Some(reason) = field.locked {
                let reason = reason.get(kit.language);
                let title = field.title();
                ui.interact(rect, id, Sense::hover())
                    .on_hover_text(format!("{title}: {reason}"));
                continue;
            }
            let place = (spot.page, at);
            match field.kind {
                FieldKind::Check | FieldKind::Radio { .. } => {
                    self.button(ui, kit, field, widget, rect, id);
                }
                FieldKind::Choice { can_type, .. } => {
                    let mut menu = rect;
                    if can_type {
                        let side = rect.height().min(24.0).min(rect.width() / 2.0);
                        menu = rect.with_min_x(rect.right() - side);
                        let text = rect.with_max_x(menu.left());
                        self.line(ui, kit, session, field, (text, place), spot.scale);
                    }
                    self.choice(ui, kit, field, (menu, rect), id);
                }
                _ => self.line(ui, kit, session, field, (rect, place), spot.scale),
            }
        }
    }

    fn button(&mut self, ui: &Ui, kit: &Kit, field: &Field, widget: &Widget, rect: Rect, id: Id) {
        let Some(state) = widget.state.as_deref() else {
            return;
        };
        let response = ui.interact(rect, id, Sense::click());
        let is_on = field.is_on(Some(state));
        let is_radio = matches!(field.kind, FieldKind::Radio { .. });
        let label = match is_radio {
            true => format!("{}: {}", field.title(), field.label(state)),
            false => field.title().to_owned(),
        };
        response.widget_info(|| {
            let role = if is_radio {
                Role::RadioButton
            } else {
                Role::CheckBox
            };
            WidgetInfo::selected(role, true, is_on, &label)
        });
        frame(ui, kit, field, rect, &response);
        if response.clicked()
            && let Some(value) = field.pressed(state)
        {
            self.filled.push((field.id, value));
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label);
    }

    fn choice(&mut self, ui: &Ui, kit: &Kit, field: &Field, (rect, whole): (Rect, Rect), id: Id) {
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::ComboBox, true, field.title());
            info.current_text_value = Some(field.text());
            info
        });
        frame(ui, kit, field, whole, &response);
        let is_list = matches!(field.kind, FieldKind::Choice { is_list: true, .. });
        if !is_list {
            let center = rect.right_center() - vec2(rect.height().min(24.0) / 2.0, 0.0);
            let half = (rect.height() * 0.16).clamp(2.0, 5.0);
            let arrow = vec![
                center + vec2(-half, -half * 0.6),
                center + vec2(half, -half * 0.6),
                center + vec2(0.0, half * 0.8),
            ];
            let color = Color32::from_gray(0x50);
            ui.painter()
                .add(Shape::convex_polygon(arrow, color, Stroke::NONE));
        }
        let is_multiple = matches!(
            field.kind,
            FieldKind::Choice {
                is_multiple: true,
                ..
            }
        );
        let popup = Popup::menu(&response)
            .width(whole.width().max(120.0))
            .accessible_name(field.title());
        popup
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    self.options(ui, kit.language, field, is_multiple);
                });
            });
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(field.title());
    }

    fn options(&mut self, ui: &mut Ui, language: Language, field: &Field, is_multiple: bool) {
        for option in &field.options {
            let mut is_on = field.is_on(Some(&option.value));
            if is_multiple {
                if ro_view_kit::menu_checkbox(ui, &mut is_on, &option.label).changed() {
                    let mut value = field.value.clone();
                    value.retain(|known| *known != option.value);
                    value.extend(is_on.then(|| option.value.clone()));
                    self.filled.push((field.id, value));
                }
            } else if ui.selectable_label(is_on, &option.label).clicked() {
                self.filled.push((field.id, vec![option.value.clone()]));
                ui.close();
            }
        }
        if !field.value.is_empty() {
            ui.separator();
            if ui.button(language.pick("Очистить", "Clear")).clicked() {
                self.filled.push((field.id, Vec::new()));
                ui.close();
            }
        }
    }

    /// Поле с текстом: до щелчка его рисует страница, затем — поле ввода.
    fn line(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        field: &Field,
        (rect, place): (Rect, (usize, usize)),
        scale: f32,
    ) {
        let id = ui.scope_id().with(("field text", place));
        let is_mine = |entry: &Entry| entry.place == place && entry.field == field.id;
        if !self.entry.as_ref().is_some_and(is_mine) {
            let response = ui.interact(rect, id, Sense::click());
            response.widget_info(|| {
                let text = field.text();
                let mut info = WidgetInfo::text_edit(true, &text, &text, field.title());
                info.label = Some(field.title().to_owned());
                info
            });
            frame(ui, kit, field, rect, &response);
            if response.clicked() || response.gained_focus() {
                self.commit(session);
                self.entry = Some(Entry {
                    field: field.id,
                    place,
                    text: field.text(),
                    is_started: false,
                    is_seen: true,
                });
                ui.scroll_to_rect(rect.expand(24.0), None);
                ui.ctx().request_repaint();
            }
            response
                .on_hover_cursor(CursorIcon::Text)
                .on_hover_text(field.title());
            return;
        }
        let Some(entry) = &mut self.entry else {
            return;
        };
        entry.is_seen = true;
        let (is_multiline, limit) = match field.kind {
            FieldKind::Text {
                is_multiline,
                limit,
            } => (is_multiline, limit),
            _ => (false, None),
        };
        // Повёрнутое поле набирается обычной строкой поверх него.
        let least = vec2(90.0, 18.0);
        let rect = match rect.width() < rect.height() && !is_multiline {
            true => Rect::from_center_size(rect.center(), rect.size().max(least)),
            false => rect,
        };
        let size = match is_multiline {
            true => 12.0 * scale,
            false => (rect.height() * 0.62).min(14.0 * scale),
        };
        let edit = match is_multiline {
            true => TextEdit::multiline(&mut entry.text),
            false => ro_view_kit::singleline(&mut entry.text),
        };
        let align = match is_multiline {
            true => Align2::LEFT_TOP,
            false => Align2::LEFT_CENTER,
        };
        // Номер поля ввода другой: фокус прежнего места его не заменяет.
        let id = id.with("edit");
        let edit = edit
            .id(id)
            .font(FontId::proportional(size.max(8.0)))
            .text_color(Color32::BLACK)
            .frame(egui::Frame::NONE)
            .margin(Margin::symmetric(2, 0))
            .align(align)
            .min_size(rect.size())
            .char_limit(limit.unwrap_or(usize::MAX));
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        let line = Stroke::new(2.0, kit.colors.focus);
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Outside);
        let response = ui.put(rect, edit);
        let text = entry.text.clone();
        response.widget_info(|| {
            let mut info = WidgetInfo::text_edit(true, &text, &text, field.title());
            info.label = Some(field.title().to_owned());
            info
        });
        if !std::mem::replace(&mut entry.is_started, true) {
            response.request_focus();
            return;
        }
        if response.lost_focus() {
            match ui.input(|input| input.key_pressed(Key::Escape)) {
                true => self.entry = None,
                false => self.commit(session),
            }
        }
    }
}

/// Подсветка места и рамка фокуса.
fn frame(ui: &Ui, kit: &Kit, field: &Field, rect: Rect, response: &Response) {
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, TINT);
    if field.is_required && field.value.is_empty() {
        let line = Stroke::new(1.0, REQUIRED);
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    }
    if response.has_focus() {
        let line = Stroke::new(2.0, kit.colors.focus);
        painter.rect_stroke(rect.expand(1.0), 1.0, line, StrokeKind::Outside);
    }
    if response.gained_focus() {
        ui.scroll_to_rect(rect.expand2(Vec2::splat(24.0)), None);
    }
}

/// Сколько обязательных полей ещё пусто.
pub fn unfilled(session: &PdfSession, language: Language) -> Option<String> {
    let fields = session.model().fields.iter();
    let is_left =
        |field: &&Field| field.is_required && field.value.is_empty() && field.locked.is_none();
    let count = fields.filter(is_left).count();
    (count > 0).then(|| {
        tr!(
            language,
            "Не заполнено обязательных полей: {count}",
            "Required fields left empty: {count}"
        )
    })
}
