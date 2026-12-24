//! Общая геометрия команд. Размер кнопки зависит от ширины подписи.
use super::{Tools, hint};
use egui::{Align, Align2, Button, Layout, Popup, Rect, Ui, vec2};
use ro_shell::Command;
use ro_view_kit::{Icon, paint_icon};

pub(super) fn group(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(4., 2.);
        let row =
            ui.allocate_ui_with_layout(vec2(0., 62.), Layout::left_to_right(Align::Center), body);
        let font = ro_view_kit::control_font(ui, 11.);
        let width = ui
            .painter()
            .layout_no_wrap(
                title.to_owned(),
                font.clone(),
                ui.visuals().weak_text_color(),
            )
            .size()
            .x;
        let (rect, _) = ui.allocate_exact_size(
            vec2(row.response.rect.width().max(width), 16.),
            egui::Sense::hover(),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            title,
            font,
            ui.visuals().weak_text_color(),
        );
    });
    ui.separator();
}

pub(super) fn stack(ui: &mut Ui, mut body: impl FnMut(&mut Ui, bool)) {
    ui.vertical(|ui| {
        for top in [true, false] {
            ui.allocate_ui_with_layout(vec2(0., 29.), Layout::left_to_right(Align::Center), |ui| {
                body(ui, top)
            });
        }
    });
}

pub(in crate::toolbar) fn tile(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let font = ro_view_kit::control_font(ui, 12.);
    let width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), ui.visuals().text_color())
        .size()
        .x;
    let response = ui.add_enabled(
        enabled,
        Button::new("")
            .min_size(vec2((width + 14.).max(56.), 60.))
            .frame_when_inactive(false),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label));
    let rect = response.rect;
    let color = if enabled {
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
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center_top() + vec2(0., 18.), vec2(25., 25.)),
        icon,
        ink,
    );
    ui.painter().text(
        rect.center_bottom() - vec2(0., 4.),
        Align2::CENTER_BOTTOM,
        label,
        font,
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
        Popup::menu(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(310.);
                egui::ScrollArea::vertical()
                    .max_height(380.)
                    .show(ui, |ui| body(ui, self));
            });
    }
}
