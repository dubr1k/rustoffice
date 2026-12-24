//! Список страниц PDF: выделение подряд, перетаскивание и меню.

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
    current: Option<(ro_session::DocumentId, usize, u32)>,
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
        let height = if preview.is_some() {
            super::cards::height(ui, false)
        } else {
            (ui.text_style_height(&TextStyle::Body) + 10.0)
                .ceil()
                .max(26.0)
        };
        let key = |page| Some((session.id(), page, height.to_bits()));
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        let current = key(selection.page);
        if self.current != current {
            let top = (selection.page as f32 + 0.5) * height - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset(top.max(0.0));
            self.current = current;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let editable = session.model().read_only.is_none();
        area.show_rows(ui, height, count, |ui, rows| {
            let first = ui.next_widget_position().y - rows.start as f32 * height;
            for index in rows {
                let is_on = pages.contains(&index);
                let response = row(
                    ui,
                    kit,
                    session,
                    index,
                    is_on,
                    height,
                    preview.as_deref_mut(),
                );
                let shift = ui.input(|input| input.modifiers.shift);
                if response.clicked() {
                    let range = match shift {
                        true => self.anchor.min(index)..self.anchor.max(index) + 1,
                        false => index..index + 1,
                    };
                    self.current = key(range.start);
                    output.push(Request::ShowPages(range));
                } else if (response.secondary_clicked() || response.drag_started()) && !is_on {
                    self.current = key(index);
                    output.push(Request::ShowPages(index..index + 1));
                }
                if editable && (response.dragged() || response.drag_stopped()) {
                    let moved = if is_on {
                        pages.clone()
                    } else {
                        index..index + 1
                    };
                    if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                        let gap = ((pointer.y - first) / height).round().max(0.0) as usize;
                        let gap = gap.min(count);
                        let is_moving = gap < moved.start || gap > moved.end;
                        if is_moving && response.dragged() {
                            let y = first + gap as f32 * height;
                            let stroke = Stroke::new(2.0, kit.colors.focus);
                            ui.painter().hline(ui.max_rect().x_range(), y, stroke);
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
                    response.context_menu(&mut *menu);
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
        let (response, area) =
            super::cards::card(ui, kit, &text, is_on, height, size, Sense::click_and_drag());
        if ui.is_rect_visible(area) {
            view.thumbnail(ui, page, area);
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
    line.add(label);
    response
}
