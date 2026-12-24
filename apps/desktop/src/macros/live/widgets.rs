//! Элементы открытой формы.

use std::collections::HashMap;

use egui::{
    Align, Button, Color32, CornerRadius, Id, Layout, Rect, Response, RichText, Sense, Slider,
    SliderOrientation, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2,
};
use ro_automation::{Act, Pane};
use ro_macros::ControlKind;
use ro_view_kit::{SCREEN_PER_POINT, rgb};

use super::super::form::{BORDER, MAX_SIDE, SURFACE};
use super::lists;

/// Высота корешков у набора страниц.
const TABS: f32 = 18.0 * SCREEN_PER_POINT;

fn id(pane: usize, at: usize) -> Id {
    Id::unique(("macro-item", pane, at))
}

/// Форма, которую рисуют, и собранные действия.
pub(super) struct Board<'a> {
    pub id: usize,
    pub pane: &'a mut Pane,
    pub acts: &'a mut Vec<Act>,
    /// Под какими именами элементы стоят в окне: так форма узнаёт, где ввод.
    pub ids: &'a mut HashMap<usize, Id>,
}

fn scaled(own: f64) -> f32 {
    own.clamp(-MAX_SIDE, MAX_SIDE) as f32 * SCREEN_PER_POINT
}

/// Рисунки и вкладки лежат под остальными элементами. Дальше порядок обхода
/// клавишей Tab.
fn order(kind: ControlKind, tab_index: i16) -> (u8, i16) {
    match kind {
        ControlKind::Image | ControlKind::TabStrip => (0, tab_index),
        _ => (1, tab_index),
    }
}

impl Board<'_> {
    /// Элементы окна, рамки или страницы.
    pub fn inside(&mut self, ui: &mut Ui, parent: Option<usize>, area: Rect) {
        let own = self.pane.inside(parent);
        let mut all: Vec<(usize, (u8, i16))> = own
            .filter(|(_, own)| own.control.is_visible)
            .map(|(at, own)| (at, order(own.control.kind, own.control.tab_index)))
            .collect();
        all.sort_by_key(|(_, order)| *order);
        for (at, _) in all {
            let place = self.pane.items[at].control.placement;
            let size = vec2(scaled(place.width).max(1.0), scaled(place.height).max(1.0));
            let corner = area.min + vec2(scaled(place.left), scaled(place.top));
            let rect = Rect::from_min_size(corner, size);
            let shown = rect.intersect(area).intersect(ui.clip_rect());
            if !shown.is_positive() {
                continue;
            }
            let is_live = self.pane.is_live(at);
            let builder = UiBuilder::new()
                .id_salt(at)
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min));
            ui.scope_builder(builder, |ui| {
                ui.shrink_clip_rect(area);
                if !is_live {
                    ui.disable();
                }
                let font = &self.pane.items[at].control.font;
                if font.size > 0.0 {
                    let size = font.size.clamp(4.0, 72.0) as f32 * SCREEN_PER_POINT;
                    ui.style_mut().override_font_id = Some(ro_view_kit::control_font(ui, size));
                }
                self.item(ui, at, rect);
            });
        }
    }

    /// Подпись с цветом и начертанием элемента.
    fn caption(&self, at: usize) -> RichText {
        let own = &self.pane.items[at].control;
        let mut text = RichText::new(&own.caption);
        if own.font.is_bold {
            text = text.strong();
        }
        if own.font.is_italic {
            text = text.italics();
        }
        if own.font.is_underlined {
            text = text.underline();
        }
        text.color(own.color.map_or(Color32::BLACK, rgb))
    }

    fn fill(&self, at: usize, usual: Color32) -> Color32 {
        self.pane.items[at].control.background.map_or(usual, rgb)
    }

    fn boxed(&self, ui: &Ui, rect: Rect, fill: Color32) {
        ui.painter().rect_filled(rect, 0.0, fill);
        let line = Stroke::new(1.0, BORDER);
        ui.painter()
            .rect_stroke(rect, 0.0, line, StrokeKind::Inside);
    }

    /// Общее для всех элементов: ввод, двойной щелчок и подсказка.
    fn noted(&mut self, response: Response, at: usize) -> Response {
        self.ids.insert(at, response.id);
        if response.gained_focus() && self.pane.focus != Some(at) {
            self.acts.push(Act::Focus(at));
        }
        if response.double_clicked() {
            self.acts.push(Act::DoublePress(Some(at)));
        }
        match self.pane.items[at].control.tip.as_str() {
            "" => response,
            tip => response.on_hover_text(tip),
        }
    }

    fn press(&mut self, response: Response, at: usize) {
        let response = self.noted(response, at);
        if response.clicked() {
            self.acts.push(Act::Press(Some(at)));
        }
    }

    fn item(&mut self, ui: &mut Ui, at: usize, rect: Rect) {
        let kind = self.pane.items[at].control.kind;
        match kind {
            ControlKind::Label => {
                if let Some(color) = self.pane.items[at].control.background {
                    ui.painter().rect_filled(rect, 0.0, rgb(color));
                }
                let label = egui::Label::new(self.caption(at)).wrap();
                let response = ui.add(label.selectable(false).sense(Sense::CLICK));
                self.press(response, at);
            }
            ControlKind::CommandButton | ControlKind::ToggleButton => {
                let is_on = self.pane.items[at].is_on() == Some(true);
                let is_down = kind == ControlKind::ToggleButton && is_on;
                let fill = self.fill(at, Color32::from_rgb(225, 225, 225));
                let button = Button::new(self.caption(at))
                    .fill(fill)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::ZERO)
                    .selected(is_down)
                    .wrap();
                let response = ui.put(rect, button);
                self.press(response, at);
            }
            ControlKind::CheckBox | ControlKind::OptionButton => {
                let is_on = self.pane.items[at].is_on();
                let caption = self.caption(at);
                let response = match kind {
                    ControlKind::CheckBox => {
                        let mut own = is_on == Some(true);
                        let own = egui::Checkbox::new(&mut own, caption);
                        ui.put(rect, own.indeterminate(is_on.is_none()))
                    }
                    _ => {
                        let own = egui::RadioButton::new(is_on == Some(true), caption);
                        ui.put(rect, own)
                    }
                };
                self.press(response, at);
            }
            ControlKind::TextBox => {
                self.text(ui, at, rect);
            }
            ControlKind::ComboBox => self.combo(ui, at, rect),
            ControlKind::ListBox => {
                let fill = self.fill(at, Color32::WHITE);
                self.boxed(ui, rect, fill);
                let own = ui.interact(rect, id(self.id, at), Sense::focusable_noninteractive());
                if own.has_focus() {
                    let line = ui.visuals().selection.stroke;
                    ui.painter()
                        .rect_stroke(rect, 0.0, line, StrokeKind::Inside);
                }
                self.noted(own.clone(), at);
                let picked = lists::list(ui, &self.pane.items[at], rect.shrink(1.0), at);
                let picked = picked.or_else(|| self.step(ui, &own, at));
                if picked.as_ref().is_some_and(|own| own.is_double) {
                    self.acts.push(Act::DoublePress(Some(at)));
                } else if let Some(picked) = picked {
                    self.choose(at, picked.row);
                }
            }
            ControlKind::Frame => {
                let fill = self.fill(at, SURFACE);
                ui.painter().rect_filled(rect, 0.0, fill);
                let border = rect.with_min_y(rect.top() + 6.0);
                let line = Stroke::new(1.0, BORDER);
                ui.painter()
                    .rect_stroke(border, 0.0, line, StrokeKind::Inside);
                let title = Rect::from_min_size(rect.min + vec2(8.0, 0.0), rect.size());
                let caption = self.caption(at).background_color(fill);
                ui.scope_builder(UiBuilder::new().max_rect(title), |ui| {
                    ui.add(egui::Label::new(caption).selectable(false))
                });
                self.inside(ui, Some(at), rect);
            }
            ControlKind::MultiPage | ControlKind::TabStrip => self.pages(ui, at, rect),
            // Страницу рисует её набор.
            ControlKind::Page => {}
            ControlKind::ScrollBar => self.scroll(ui, at, rect),
            ControlKind::SpinButton => self.spin(ui, at, rect),
            ControlKind::Image | ControlKind::Unknown => {
                let fill = self.fill(at, SURFACE);
                self.boxed(ui, rect, fill);
                let response = ui.interact(rect, id(self.id, at), Sense::CLICK);
                self.press(response, at);
            }
        }
    }

    fn text(&mut self, ui: &mut Ui, at: usize, rect: Rect) -> Response {
        let fill = self.fill(at, Color32::WHITE);
        self.boxed(ui, rect, fill);
        let id = id(self.id, at);
        let own = &mut self.pane.items[at].control;
        // Office хранит конец строки двумя знаками.
        let mut text = own.value.replace("\r\n", "\n");
        let color = own.color.map_or(Color32::BLACK, rgb);
        let (is_multiline, is_locked) = (own.is_multiline, own.is_locked);
        let limit = match own.limit {
            0 => usize::MAX,
            limit => limit as usize,
        };
        let mut fixed = text.as_str();
        let buffer: &mut dyn egui::TextBuffer = match is_locked {
            true => &mut fixed,
            false => &mut text,
        };
        let edit = match is_multiline {
            true => TextEdit::multiline(buffer),
            false => ro_view_kit::singleline(buffer).return_key(None),
        };
        let edit = edit
            .id(id)
            .password(own.password.is_some())
            .char_limit(limit)
            .text_color(color)
            .margin(vec2(3.0, 1.0))
            .desired_width(rect.width())
            .frame(egui::Frame::NONE);
        let response = match is_multiline {
            true => {
                let area = egui::ScrollArea::vertical().id_salt(id);
                let area = area.auto_shrink([false, false]).max_height(rect.height());
                area.show(ui, |ui| ui.add(edit.min_size(rect.size()))).inner
            }
            false => ui.put(rect, edit.align(egui::Align2::LEFT_CENTER)),
        };
        if response.changed() && !is_locked {
            if is_multiline {
                text = text.replace('\n', "\r\n");
            }
            own.value.clone_from(&text);
            self.acts.push(Act::Type(at, text));
        }
        self.noted(response, at)
    }

    /// Поле со списком: текст и кнопка, которая открывает строки.
    fn combo(&mut self, ui: &mut Ui, at: usize, rect: Rect) {
        let width = 18.0_f32.min(rect.width() / 2.0);
        let split = pos2(rect.right() - width, rect.top());
        let field = Rect::from_min_max(rect.min, pos2(split.x, rect.bottom()));
        let is_strict = self.pane.items[at].control.is_strict;
        let shown = match is_strict {
            true => {
                let fill = self.fill(at, Color32::WHITE);
                let text = RichText::new(&self.pane.items[at].control.value);
                let button = Button::new(text.color(Color32::BLACK))
                    .fill(fill)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::ZERO)
                    .truncate();
                let own = ui.put(field, button);
                self.noted(own, at)
            }
            false => self.text(ui, at, field),
        };
        let arrow = Rect::from_min_max(split, rect.max);
        let button = Button::new("⏷")
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::ZERO)
            .sense(Sense::CLICK);
        let button = ui.put(arrow, button);
        // У поля с готовыми строками список открывает и щелчок по тексту.
        let is_pressed = button.clicked() || is_strict && shown.clicked();
        let is_locked = self.pane.items[at].control.is_locked;
        let popup = egui::Popup::menu(&button)
            .id(id(self.id, at).with("rows"))
            .open_memory((is_pressed && !is_locked).then_some(egui::SetOpenCommand::Toggle))
            .width(rect.width());
        let picked = popup.show(|ui| {
            let item = &self.pane.items[at];
            let row = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
            let rows = item.rows.len().clamp(1, 12) as f32;
            let size = vec2(rect.width().max(80.0), row * rows + 2.0);
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            lists::list(ui, item, area, at)
        });
        let picked = picked.and_then(|own| own.inner);
        let picked = picked.or_else(|| self.step(ui, &shown, at));
        if let Some(picked) = picked {
            self.choose(at, picked.row);
        }
    }

    /// Стрелки вверх и вниз выбирают соседнюю строку.
    fn step(&self, ui: &Ui, response: &Response, at: usize) -> Option<lists::Picked> {
        if !response.has_focus() {
            return None;
        }
        let (up, down) = ui.input(|input| {
            let own = |key| input.key_pressed(key);
            (own(egui::Key::ArrowUp), own(egui::Key::ArrowDown))
        });
        let own = &self.pane.items[at];
        let row = match (up, down, own.index()) {
            (true, false, Some(row)) => row.checked_sub(1)?,
            (false, true, Some(row)) => row + 1,
            (false, true, None) => 0,
            _ => return None,
        };
        (row < own.rows.len()).then_some(lists::Picked {
            row,
            is_double: false,
        })
    }

    fn choose(&mut self, at: usize, row: usize) {
        let own = &self.pane.items[at];
        if own.control.is_locked {
            return;
        }
        let mut chosen = vec![row];
        if own.control.is_multiple {
            chosen = own.chosen.clone();
            match chosen.binary_search(&row) {
                Ok(place) => {
                    chosen.remove(place);
                }
                Err(place) => chosen.insert(place, row),
            }
        }
        self.acts.push(Act::Choose(at, chosen));
    }

    fn pages(&mut self, ui: &mut Ui, at: usize, rect: Rect) {
        let is_multi = self.pane.items[at].control.kind == ControlKind::MultiPage;
        let pages: Vec<(usize, String, bool)> = match is_multi {
            true => {
                let own = self.pane.inside(Some(at));
                own.map(|(page, own)| {
                    let own = &own.control;
                    let is_open = own.is_visible && own.is_enabled;
                    (page, own.caption.clone(), is_open)
                })
                .collect()
            }
            false => {
                let own = self.pane.items[at].control.tabs.iter().enumerate();
                own.map(|(index, own)| (index, own.clone(), true)).collect()
            }
        };
        let current = usize::try_from(self.pane.items[at].control.position).unwrap_or_default();
        let body = rect.with_min_y((rect.top() + TABS).min(rect.bottom()));
        self.boxed(ui, body, SURFACE);
        let head = rect.with_max_y(body.top());
        let builder = UiBuilder::new()
            .max_rect(head)
            .layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(builder, |ui| {
            for (index, (page, title, is_open)) in pages.iter().enumerate() {
                if is_multi && !self.pane.items[*page].control.is_visible {
                    continue;
                }
                let button = Button::selectable(index == current, title);
                let own = ui
                    .push_id(index, |ui| ui.add_enabled(*is_open, button))
                    .inner;
                if own.clicked() && index != current {
                    self.acts.push(Act::Page(at, index));
                }
            }
        });
        if let Some((page, ..)) = pages.get(current).filter(|_| is_multi) {
            self.inside(ui, Some(*page), body);
        }
    }

    fn scroll(&mut self, ui: &mut Ui, at: usize, rect: Rect) {
        let own = &mut self.pane.items[at].control;
        let [least, most] = own.range.unwrap_or([0, 100]);
        let mut position = own.position;
        let is_wide = rect.width() > rect.height();
        ui.spacing_mut().slider_width = match is_wide {
            true => rect.width(),
            false => rect.height(),
        };
        ui.spacing_mut().interact_size.y = rect.width().min(rect.height());
        // У вертикальной полосы наименьшее значение сверху.
        let (range, orientation) = match is_wide {
            true => (least..=most, SliderOrientation::Horizontal),
            false => (most..=least, SliderOrientation::Vertical),
        };
        let slider = Slider::new(&mut position, range)
            .orientation(orientation)
            .step_by(f64::from(own.steps[0].max(1)))
            .show_value(false);
        let response = ui.put(rect, slider);
        if position != own.position && !own.is_locked {
            own.position = position;
            self.acts.push(Act::Turn(at, position));
        }
        self.noted(response, at);
    }

    fn spin(&mut self, ui: &mut Ui, at: usize, rect: Rect) {
        let own = &self.pane.items[at].control;
        let [least, most] = own.range.unwrap_or([0, 100]);
        let step = own.steps[0].max(1);
        let (position, is_locked) = (own.position, own.is_locked);
        let is_wide = rect.width() > rect.height();
        let (first, second) = match is_wide {
            true => rect.split_left_right_at_fraction(0.5),
            false => rect.split_top_bottom_at_fraction(0.5),
        };
        let (up, down, more, less) = match is_wide {
            true => (second, first, "⏵", "⏴"),
            false => (first, second, "⏶", "⏷"),
        };
        for (place, sign, change) in [(down, less, -step), (up, more, step)] {
            let button = Button::new(sign)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::ZERO);
            let response = ui.put(place, button);
            // Ввод держит кнопка «больше».
            self.ids.insert(at, response.id);
            if response.clicked() && !is_locked {
                let next = position.saturating_add(change);
                let next = next.clamp(least.min(most), least.max(most));
                self.acts.push(Act::Turn(at, next));
            }
        }
    }
}
