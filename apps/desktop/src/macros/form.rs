//! Вид формы: где стоят элементы и что на них написано.

use egui::{Align2, Color32, Painter, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use ro_macros::{Control, ControlKind, Form};
use ro_view_kit::{Kit, SCREEN_PER_POINT, rgb};

/// Форма рисуется обычными цветами Windows и от темы окна не зависит.
pub(super) const SURFACE: Color32 = Color32::from_rgb(240, 240, 240);
pub(super) const BORDER: Color32 = Color32::from_rgb(122, 122, 122);
const TITLE: f32 = 24.0;
/// Больше этого форму не рисуем, даже если в файле записан огромный размер.
pub(super) const MAX_SIDE: f64 = 4000.0;

pub(super) fn show(ui: &mut Ui, kit: &Kit, form: &Form) {
    let language = kit.language;
    if form.is_damaged {
        let text = language.pick(
            "Часть элементов прочитать не удалось.",
            "Some controls could not be read.",
        );
        ui.label(egui::RichText::new(text).color(kit.colors.warning));
    }
    let side = |own: f64| own.clamp(40.0, MAX_SIDE) as f32 * SCREEN_PER_POINT;
    let size = vec2(side(form.width), side(form.height));
    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(size + vec2(16.0, TITLE + 16.0), Sense::hover());
            response.widget_info(|| {
                let role = egui::accesskit::Role::Image;
                egui::WidgetInfo::labeled(role, true, describe(form))
            });
            let painter = ui.painter_at(rect);
            let title = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(size.x, TITLE));
            painter.rect_filled(title, 0.0, Color32::WHITE);
            let place = title.left_center() + vec2(8.0, 0.0);
            let font = ro_view_kit::control_font(ui, 13.0);
            painter.text(
                place,
                Align2::LEFT_CENTER,
                &form.caption,
                font,
                Color32::BLACK,
            );
            let body = Rect::from_min_size(title.left_bottom(), size);
            painter.rect_filled(body, 0.0, form.background.map_or(SURFACE, rgb));
            let frame = title.union(body);
            let line = Stroke::new(1.0, BORDER);
            painter.rect_stroke(frame, 0.0, line, egui::StrokeKind::Inside);
            for control in &form.controls {
                draw(ui, &painter.with_clip_rect(body), body.min, control);
            }
        });
}

/// Подписи формы одной строкой — для программ экранного доступа.
fn describe(form: &Form) -> String {
    let mut parts = vec![form.caption.clone()];
    form.walk(&mut |control| {
        let text = match control.caption.is_empty() {
            true => &control.name,
            false => &control.caption,
        };
        parts.push(text.clone());
    });
    parts.join(", ")
}

fn draw(ui: &Ui, painter: &Painter, origin: egui::Pos2, control: &Control) {
    let place = control.placement;
    let scaled = |own: f64| own.clamp(-MAX_SIDE, MAX_SIDE) as f32 * SCREEN_PER_POINT;
    let size = vec2(scaled(place.width).max(0.0), scaled(place.height).max(0.0));
    let rect = Rect::from_min_size(origin + vec2(scaled(place.left), scaled(place.top)), size);
    let line = Stroke::new(1.0, BORDER);
    let ink = control.color.map_or(Color32::BLACK, rgb);
    let size = if control.font.size > 0.0 {
        control.font.size
    } else {
        8.0
    };
    let font = ro_view_kit::control_font(ui, size.clamp(4.0, 72.0) as f32 * SCREEN_PER_POINT);
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    let fill = |standard: Color32| control.background.map_or(standard, rgb);
    let text = |place, align: Align2, text: &str| {
        painter.text(place, align, text, font.clone(), ink);
    };
    let boxed = |standard: Color32| {
        painter.rect_filled(rect, 0.0, fill(standard));
        painter.rect_stroke(rect, 0.0, line, egui::StrokeKind::Inside);
    };
    let left = rect.left_center() + vec2(4.0, 0.0);
    match control.kind {
        ControlKind::Label => text(rect.min, Align2::LEFT_TOP, &control.caption),
        ControlKind::TextBox if !control.is_multiline => {
            boxed(Color32::WHITE);
            text(left, Align2::LEFT_CENTER, &shown_value(control));
        }
        ControlKind::TextBox | ControlKind::ListBox => {
            boxed(Color32::WHITE);
            let place = rect.min + vec2(4.0, 3.0);
            text(place, Align2::LEFT_TOP, &shown_value(control));
        }
        ControlKind::ComboBox => {
            boxed(Color32::WHITE);
            text(left, Align2::LEFT_CENTER, &control.value);
            let place = rect.right_center() - vec2(4.0, 0.0);
            text(place, Align2::RIGHT_CENTER, "▾");
        }
        ControlKind::CommandButton | ControlKind::ToggleButton => {
            boxed(Color32::from_rgb(225, 225, 225));
            text(rect.center(), Align2::CENTER_CENTER, &control.caption);
        }
        ControlKind::CheckBox | ControlKind::OptionButton => {
            let center = pos2(rect.left() + 8.0, rect.center().y);
            let is_on = control.value == "1";
            if control.kind == ControlKind::CheckBox {
                let mark = Rect::from_center_size(center, vec2(12.0, 12.0));
                painter.rect_filled(mark, 0.0, Color32::WHITE);
                painter.rect_stroke(mark, 0.0, line, egui::StrokeKind::Inside);
                if is_on {
                    painter.rect_filled(mark.shrink(3.0), 0.0, ink);
                }
            } else {
                painter.circle(center, 6.0, Color32::WHITE, line);
                if is_on {
                    painter.circle_filled(center, 3.0, ink);
                }
            }
            let place = center + vec2(12.0, 0.0);
            text(place, Align2::LEFT_CENTER, &control.caption);
        }
        ControlKind::Frame | ControlKind::Page => {
            boxed(SURFACE);
            let place = rect.min + vec2(8.0, 0.0);
            text(place, Align2::LEFT_TOP, &control.caption);
        }
        ControlKind::MultiPage | ControlKind::TabStrip => {
            boxed(SURFACE);
            let pages = control.children.iter().map(|page| page.caption.as_str());
            let names: Vec<&str> = match control.kind {
                ControlKind::MultiPage => pages.collect(),
                _ => control.tabs.iter().map(String::as_str).collect(),
            };
            let place = rect.min + vec2(6.0, 2.0);
            text(place, Align2::LEFT_TOP, &names.join("  |  "));
        }
        ControlKind::ScrollBar | ControlKind::SpinButton | ControlKind::Image => boxed(SURFACE),
        ControlKind::Unknown => {
            boxed(SURFACE);
            text(rect.center(), Align2::CENTER_CENTER, &control.name);
        }
    }
    // У набора страниц видна первая.
    let children = match control.kind {
        ControlKind::MultiPage => &control.children[..control.children.len().min(1)],
        _ => &control.children[..],
    };
    for child in children {
        draw(ui, &painter, rect.min, child);
    }
}

/// Содержимое поля. Пароль закрыт своим знаком.
fn shown_value(control: &Control) -> String {
    match control.password {
        Some(mark) => mark.to_string().repeat(control.value.chars().count()),
        None => control.value.clone(),
    }
}
