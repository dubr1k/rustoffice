//! Поиск команд по названию и синонимам.

use egui::{Align2, Area, Frame, Id, Key, Modifiers, Order, ScrollArea, Sense, Ui, vec2};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_shell::{Entry, search};
use ro_view_kit::Kit;

use crate::request::Request;

const ROW: f32 = 30.0;

#[derive(Default)]
pub struct Palette {
    query: String,
    chosen: usize,
    is_ready: bool,
}

impl Palette {
    /// `false` — список закрыт.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        document: Option<&OpenDocument>,
        output: &mut Vec<Request>,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let language = kit.language;
        let none = Modifiers::NONE;
        let (escape, down, up, enter) = ctx.input_mut(|input| {
            (
                input.consume_key(none, Key::Escape),
                input.consume_key(none, Key::ArrowDown),
                input.consume_key(none, Key::ArrowUp),
                input.consume_key(none, Key::Enter),
            )
        });
        if escape {
            return false;
        }
        let mut taken = None;
        let width = (ctx.content_rect().width() - 40.0).min(560.0);
        let area = Area::new(Id::unique("palette"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 70.0));
        let shown = area.show(&ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(width);
                let hint = language.pick("Найти команду", "Search commands");
                let field = ro_view_kit::singleline(&mut self.query)
                    .hint_text(hint)
                    .margin(egui::Margin::symmetric(10, 7))
                    .desired_width(f32::INFINITY);
                let field = ui.add(field).accessible_name(hint);
                let reset = !self.is_ready || field.changed();
                if !self.is_ready {
                    field.request_focus();
                    self.is_ready = true;
                }
                let found = search(&self.query, language, document);
                if field.changed() {
                    self.chosen = 0;
                } else if down {
                    self.chosen += 1;
                } else if up {
                    self.chosen = self.chosen.saturating_sub(1);
                }
                self.chosen = self.chosen.min(found.len().saturating_sub(1));
                if enter {
                    taken = found.get(self.chosen).copied();
                }
                ui.add_space(6.0);
                if found.is_empty() {
                    ui.weak(language.pick(
                        "Таких команд нет или они сейчас недоступны.",
                        "No such commands, or they are not available now.",
                    ));
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                let height =
                    (ctx.content_rect().bottom() - ui.cursor().top() - 24.0).clamp(ROW, 340.0);
                let mut list = ScrollArea::vertical()
                    .max_height(height)
                    // У Area остаётся высота предыдущего поиска. Короткий список
                    // сожмётся сам, длинному сразу даём всю доступную высоту.
                    .min_scrolled_height(height);
                if reset {
                    list = list.vertical_scroll_offset(0.0);
                }
                list.show(ui, |ui| {
                    for (index, entry) in found.iter().enumerate() {
                        let selected = index == self.chosen;
                        let response = row(ui, kit, language, entry, selected);
                        // При ручной прокрутке выделенная команда может оставаться за краем.
                        if selected && (down || up) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            taken = Some(*entry);
                        }
                    }
                });
            });
        });
        // Щелчок мимо списка закрывает его.
        let outside = ctx.input(|input| {
            let point = input.pointer.interact_pos();
            input.pointer.any_pressed()
                && point.is_some_and(|point| !shown.response.rect.contains(point))
        });
        if let Some(entry) = taken {
            output.push(entry.command.clone().into());
            return false;
        }
        !outside
    }
}

fn row(
    ui: &mut Ui,
    kit: &Kit,
    language: Language,
    entry: &Entry,
    is_chosen: bool,
) -> egui::Response {
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let title = entry.title.get(language);
    // В AppKit ListBoxOption без родительского списка превращается
    // в текст без имени. Каждая строка запускает отдельную команду.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let colors = kit.colors;
    if is_chosen {
        ui.painter().rect_filled(rect, 6.0, colors.selection);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, colors.hover);
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let painter = ui.painter();
    painter.text(
        inner.left_center(),
        Align2::LEFT_CENTER,
        title,
        font.clone(),
        colors.text,
    );
    if let Some(keys) = entry.keys {
        let keys = keys.label(ui.ctx().os().is_mac());
        painter.text(
            inner.right_center(),
            Align2::RIGHT_CENTER,
            keys,
            font,
            colors.weak,
        );
    }
    response
}
