//! Список страниц PDF: выделение подряд, перетаскивание и меню.

mod choices;
mod grid;

use egui::{
    Align2, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextStyle, Ui, vec2,
};
use ro_i18n::tr;
use ro_pdf::PdfSession;
use ro_shell::Action;
use ro_shell::actions::PageAction;
use ro_view_kit::Kit;

use crate::request::Request;

/// Прокрутка списка и начало выделения с Shift.
#[derive(Default)]
pub struct Pages {
    anchor: usize,
    choices: choices::Choices,
    current: Option<(ro_session::DocumentId, usize, u32, usize)>,
}

impl Pages {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        mut preview: Option<&mut ro_pdf_view::PdfView>,
        menu: &mut dyn FnMut(&mut Ui),
        output: &mut Vec<Request>,
    ) {
        let selection = session.selection();
        let (pages, count) = (selection.pages(), session.model().pages.len());
        if selection.extent == 0 {
            self.anchor = selection.page;
        }
        let thumbnails = preview.is_some();
        self.choices
            .tools(ui, session, kit.language, thumbnails, output);
        let columns = if thumbnails {
            self.choices.columns(ui.available_width())
        } else {
            1
        };
        let width = ui.available_width() / columns as f32;
        let height = if thumbnails {
            let base = ((width - 24.).max(40.) * 1.25).min(360.).ceil();
            let size = (base * self.choices.factor()).min((width - 18.).max(40.) * 1.5);
            size + ui.text_style_height(&TextStyle::Body).ceil() + 24.
        } else {
            (ui.text_style_height(&TextStyle::Body) + 10.0)
                .ceil()
                .max(26.0)
        };
        let key = |page| Some((session.id(), page, height.to_bits(), columns));
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        let current = key(selection.page);
        if self.current != current {
            let top =
                ((selection.page / columns) as f32 + 0.5) * height - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset(top.max(0.0));
            self.current = current;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let editable = session.model().read_only.is_none();
        area.show_rows(ui, height, count.div_ceil(columns), |ui, rows| {
            let origin = ui.next_widget_position() - vec2(0., rows.start as f32 * height);
            let grid = grid::Grid {
                columns,
                height,
                width,
                origin,
            };
            ui.allocate_space(vec2(ui.available_width(), height * rows.len() as f32));
            for index in rows.start * columns..(rows.end * columns).min(count) {
                let mut cell = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(index)
                        .max_rect(grid.cell(index)),
                );
                let marked = !self.choices.marked.is_empty();
                let is_on = if marked {
                    self.choices.marked.contains(&index)
                } else {
                    pages.contains(&index)
                };
                let response = row(
                    &mut cell,
                    kit,
                    session,
                    index,
                    is_on,
                    height,
                    preview.as_deref_mut(),
                );
                let modifiers = ui.input(|input| input.modifiers);
                if response.clicked() && (modifiers.command || modifiers.ctrl) {
                    self.choices.toggle(session, index);
                } else if response.clicked() {
                    self.choices.marked.clear();
                    let range = match modifiers.shift {
                        true => self.anchor.min(index)..self.anchor.max(index) + 1,
                        false => index..index + 1,
                    };
                    self.current = key(range.start);
                    output.push(Request::ShowPages(range));
                } else if (response.secondary_clicked() || response.drag_started()) && !is_on {
                    self.choices.marked.clear();
                    self.current = key(index);
                    output.push(Request::ShowPages(index..index + 1));
                }
                if editable && !marked && (response.dragged() || response.drag_stopped()) {
                    let moved = if is_on {
                        pages.clone()
                    } else {
                        index..index + 1
                    };
                    if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                        let gap = grid.gap(pointer, count);
                        let is_moving = gap < moved.start || gap > moved.end;
                        if is_moving && response.dragged() {
                            let stroke = Stroke::new(2.0, kit.colors.focus);
                            grid.mark(ui, gap, count, stroke);
                        }
                        if is_moving && response.drag_stopped() {
                            // Место считается без самих перемещаемых страниц.
                            let to = match gap > moved.end {
                                true => gap - moved.len(),
                                false => gap,
                            };
                            let action = Action::from(PageAction::Move(moved, to));
                            output.push(action.into());
                        }
                    }
                }
                if editable {
                    response.context_menu(|ui| {
                        self.choices
                            .duplicate_menu(ui, session, kit.language, output);
                        if self.choices.marked.is_empty() {
                            menu(ui);
                        }
                    });
                }
            }
        });
    }
}

fn row(
    ui: &mut Ui,
    kit: &Kit,
    session: &PdfSession,
    index: usize,
    is_on: bool,
    height: f32,
    preview: Option<&mut ro_pdf_view::PdfView>,
) -> Response {
    let language = kit.language;
    let number = index + 1;
    let mut text = tr!(language, "Страница {number}", "Page {number}");
    let notes = session.model().pages[index].annotations.len();
    if notes > 0 {
        text += &tr!(language, " · пометок: {notes}", " · notes: {notes}");
    }
    if let Some(view) = preview {
        let page = &session.model().pages[index];
        let size = vec2(page.width, page.height);
        let short = if ui.available_width() < 130. {
            number.to_string()
        } else {
            tr!(language, "Страница {number}", "Page {number}")
        };
        let (response, area) = super::cards::card(
            ui,
            kit,
            &short,
            is_on,
            height,
            size,
            Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::accesskit::Role::ListItem, true, is_on, &text)
        });
        if ui.is_rect_visible(area) {
            view.thumbnail(ui, page, area);
            if notes > 0 {
                let label = notes.to_string();
                let badge = egui::Rect::from_center_size(
                    area.right_top() + vec2(-11., 11.),
                    vec2(21., 19.),
                );
                let painter = ui.painter();
                painter.rect_filled(badge, 5., kit.colors.accent);
                painter.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    if notes > 99 { "99+" } else { &label },
                    egui::FontId::proportional(11.),
                    kit.colors.on_accent,
                );
            }
        }
        return response;
    }
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| {
        let role = egui::accesskit::Role::ListItem;
        egui::WidgetInfo::selected(role, true, is_on, &text)
    });
    let colors = kit.colors;
    if is_on {
        ui.painter().rect_filled(rect, 5.0, colors.selection);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, colors.hover);
    }
    if response.has_focus() {
        let stroke = Stroke::new(1.5, colors.focus);
        ui.painter()
            .rect_stroke(rect, 5.0, stroke, StrokeKind::Inside);
    }
    let text = RichText::new(text).color(colors.text);
    let inner = rect.shrink2(vec2(8.0, 0.0));
    let label = egui::Label::new(text).truncate().selectable(false);
    let place = Align2::LEFT_CENTER.align_size_within_rect(inner.size(), inner);
    let mut line = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(place)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    crate::buttons::center_captions(&mut line, |ui| ui.add(label));
    response
}
