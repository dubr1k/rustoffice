//! Общая геометрия команд. Размер кнопки зависит от ширины подписи.
use super::{Tools, hint};
use egui::{Align, Button, Layout, Rect, Ui, vec2};
use ro_shell::Command;
use ro_view_kit::{Icon, paint_icon};

const ROW: f32 = 30.;
const GAP: f32 = 2.;
const BODY: f32 = 2. * ROW + GAP;
const CAPTION: f32 = 16.;
pub(super) const HEIGHT: f32 = BODY + CAPTION + 3. * GAP;

// Действия выполняем только один раз. Для отступов используем замер
// предыдущего прохода, включая смену языка, шрифта и набора команд.
fn row(ui: &mut Ui, height: f32, inset: f32, body: impl FnOnce(&mut Ui)) -> f32 {
    ui.allocate_ui_with_layout(
        vec2(0., height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_height(height);
            ui.add_space(inset);
            let left = ui.cursor().left();
            body(ui);
            (ui.min_rect().right() - left).max(0.)
        },
    )
    .inner
}

pub(super) fn group(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(4., GAP);
        ui.add_space(GAP);
        let font = ro_view_kit::control_font(ui, 11.);
        let caption =
            ui.painter()
                .layout_no_wrap(title.to_owned(), font, ui.visuals().weak_text_color());
        let width = caption.size().x;
        let id = ui.unique_id().with(("inset", title));
        let inset = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
        let content = row(ui, BODY, inset, body);
        let next = ((width - content) * 0.5).max(0.);
        if (next - inset).abs() > 0.25 {
            ui.data_mut(|d| d.insert_temp(id, next));
            ui.ctx().request_discard("ribbon group width");
        }
        let (rect, _) =
            ui.allocate_exact_size(vec2(content.max(width), CAPTION), egui::Sense::hover());
        ui.painter().galley(
            rect.center() - caption.size() * 0.5,
            caption,
            ui.visuals().weak_text_color(),
        );
    });
    ui.separator();
}

pub(super) fn field(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    row(ui, 28., 0., body);
}

pub(super) fn stack(ui: &mut Ui, mut body: impl FnMut(&mut Ui, bool)) {
    ui.vertical(|ui| {
        let id = ui.unique_id().with("row offset");
        let offset = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
        let top = row(ui, ROW, offset.max(0.), |ui| body(ui, true));
        let bottom = row(ui, ROW, (-offset).max(0.), |ui| body(ui, false));
        let next = (bottom - top) * 0.5;
        if (next - offset).abs() > 0.25 {
            ui.data_mut(|d| d.insert_temp(id, next));
            ui.ctx().request_discard("ribbon row width");
        }
    });
}

pub(in crate::toolbar) fn tile(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
) -> egui::Response {
    labeled_tile(ui, icon, label, enabled, None)
}

pub(in crate::toolbar) fn mode_tile(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
) -> egui::Response {
    labeled_tile(ui, icon, label, true, Some(active))
}

pub(in crate::toolbar) fn state_tile(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    active: Option<bool>,
) -> egui::Response {
    labeled_tile(ui, icon, label, enabled, active)
}

fn labeled_tile(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    active: Option<bool>,
) -> egui::Response {
    let font = ro_view_kit::control_font(ui, 12.);
    let caption = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, egui::Color32::PLACEHOLDER);
    let width = caption.size().x;
    let mut button = Button::new("")
        .min_size(vec2((width + 14.).max(56.), 60.))
        .frame_when_inactive(false);
    if let Some(on) = active {
        button = button.selected(on);
    }
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| match active {
        Some(on) => egui::WidgetInfo::selected(egui::accesskit::Role::Button, enabled, on, label),
        None => egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label),
    });
    let rect = response.rect;
    let color = if active == Some(true) {
        ui.visuals().hyperlink_color
    } else if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let ink = if enabled {
        match icon {
            Icon::Save | Icon::Paste | Icon::Open | Icon::Star => ui.visuals().hyperlink_color,
            Icon::Table | Icon::Check | Icon::Play => {
                if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(90, 204, 147)
                } else {
                    egui::Color32::from_rgb(15, 124, 80)
                }
            }
            _ => color,
        }
    } else {
        color
    };
    let side = 26.;
    let gap = 4.;
    let top = rect.center().y - (side + gap + caption.size().y) * 0.5;
    let center = egui::pos2(rect.center().x, top + side * 0.5);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(center, vec2(side, side)),
        icon,
        ink,
    );
    ui.painter().galley(
        egui::pos2(center.x - width * 0.5, top + side + gap),
        caption,
        color,
    );
    response
}

impl Tools<'_> {
    pub(in crate::toolbar) fn tile(
        &mut self,
        ui: &mut Ui,
        icon: Icon,
        command: Command,
        ru: &str,
        en: &str,
    ) {
        let enabled = command.is_available(Some(self.document));
        let title = hint(&command, self.language, self.is_mac);
        let label = self.language.pick(ru, en);
        if tile(ui, icon, label, enabled)
            .on_hover_text(if title.is_empty() {
                label.to_owned()
            } else {
                title
            })
            .clicked()
        {
            self.output.push(command.into());
        }
    }
    pub(super) fn menu_tile(
        &mut self,
        ui: &mut Ui,
        icon: Icon,
        label: &str,
        body: impl FnOnce(&mut Ui, &mut Self),
    ) {
        let response = tile(
            ui,
            icon,
            &format!("{label} ▾"),
            self.document.read_only().is_none(),
        );
        crate::popover::show(ui, &response, Some(310.), |ui| {
            egui::ScrollArea::vertical()
                .max_height(380.)
                .min_scrolled_height(380.)
                .show(ui, |ui| body(ui, self));
        });
    }
}
