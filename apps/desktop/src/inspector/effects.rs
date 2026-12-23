//! Эффекты и объём фигуры: тень, свечение, отражение, края, скос и камера.

use egui::{ComboBox, DragValue, Ui};
use ro_i18n::Language;
use ro_sheets::figures::EMU;
use ro_sheets::shapes::{CAMERAS, Camera, Glow, Look, LookChange, Theme};

use super::figure::LookEdit;
use super::look::{color, label};
use super::{grid, heading};
use crate::toolbar::fraction;

pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    theme: &Theme,
    look: &Look,
    output: &mut Vec<LookEdit>,
) {
    heading(ui, language.pick("Эффекты", "Effects"));
    grid(ui, "effects", |ui| {
        let effects = &look.effects;
        let shadow = (language.pick("Тень", "Shadow"), effects.shadow.is_some());
        toggle(ui, language, shadow, LookChange::Shadow, output);
        let title = language.pick("Отражение", "Reflection");
        let reflection = (title, effects.reflection.is_some());
        toggle(ui, language, reflection, LookChange::Reflection, output);
        glow(ui, language, theme, effects.glow.as_ref(), output);
        let title = language.pick("Мягкие края", "Soft edges");
        let edge = (title, effects.soft_edge, 100.0);
        size(ui, language, edge, LookChange::SoftEdge, output);
    });
    heading(ui, language.pick("Объём", "3-D"));
    grid(ui, "solid", |ui| {
        let solid = look.solid.clone().unwrap_or_default();
        let bevel = solid.top.as_ref().map_or(0, |bevel| bevel.width);
        let bevel = (language.pick("Скос", "Bevel"), bevel, 100.0);
        size(ui, language, bevel, LookChange::Bevel, output);
        let depth = (language.pick("Глубина", "Depth"), solid.depth, 1000.0);
        size(ui, language, depth, LookChange::Depth, output);
        camera(ui, language, &solid.camera, output);
    });
}

fn change(output: &mut Vec<LookEdit>, change: LookChange) {
    output.push(LookEdit::Effect(change));
}

fn toggle(
    ui: &mut Ui,
    language: Language,
    (title, is_on): (&str, bool),
    make: fn(bool) -> LookChange,
    output: &mut Vec<LookEdit>,
) {
    label(ui, title);
    let mut wanted = is_on;
    let name = language.pick("Показывать", "Show");
    ui.push_id(title, |ui| {
        if ui.checkbox(&mut wanted, name).changed() {
            change(output, make(wanted));
        }
    });
    ui.end_row();
}

/// Размер эффекта в пунктах. Ноль убирает эффект.
fn size(
    ui: &mut Ui,
    language: Language,
    (title, known, limit): (&str, i64, f64),
    make: fn(i64) -> LookChange,
    output: &mut Vec<LookEdit>,
) {
    label(ui, title);
    points(ui, language, title, (known, limit), make, output);
    ui.end_row();
}

fn points(
    ui: &mut Ui,
    language: Language,
    title: &str,
    (known, limit): (i64, f64),
    make: fn(i64) -> LookChange,
    output: &mut Vec<LookEdit>,
) {
    let before = known as f64 / EMU;
    let mut value = before;
    let field = DragValue::new(&mut value)
        .update_while_editing(false)
        .range(0.0..=limit)
        .speed(0.1)
        .max_decimals(1)
        .suffix(language.pick(" пт", " pt"))
        .custom_formatter(|value, _| fraction(value, language))
        .custom_parser(|text| {
            let digits = text.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
            digits.replace(',', ".").trim().parse().ok()
        });
    let field = ui.push_id(title, |ui| ui.add(field)).inner;
    let field = field.on_hover_text(title);
    if (field.drag_stopped() || field.lost_focus()) && (value - before).abs() > 0.04 {
        let size = (value * EMU).round() as i64;
        change(output, make(size));
    }
}

fn glow(
    ui: &mut Ui,
    language: Language,
    theme: &Theme,
    glow: Option<&Glow>,
    output: &mut Vec<LookEdit>,
) {
    let title = language.pick("Свечение", "Glow");
    label(ui, title);
    ui.horizontal(|ui| {
        let none = language.pick("Без свечения", "No glow");
        let current = glow.map(|glow| glow.color.opaque(theme));
        if let Some(picked) = color(ui, language, theme, current, (title, none)) {
            change(output, LookChange::Glow(picked));
        }
        if let Some(glow) = glow {
            let size = (glow.radius, 150.0);
            points(ui, language, title, size, LookChange::GlowSize, output);
        }
    });
    ui.end_row();
}

fn camera(ui: &mut Ui, language: Language, camera: &Camera, output: &mut Vec<LookEdit>) {
    label(ui, language.pick("Поворот", "Rotation"));
    let known = camera_name(&camera.preset, language).filter(|_| camera.rotation.is_none());
    ComboBox::from_id_salt("camera")
        .selected_text(known.unwrap_or(language.pick("Свой", "Custom")))
        .show_ui(ui, |ui| {
            for name in CAMERAS {
                let is_on = name == camera.preset && camera.rotation.is_none();
                let title = camera_name(name, language).unwrap_or(name);
                if ui.selectable_label(is_on, title).clicked() && !is_on {
                    change(output, LookChange::Camera(name.to_owned()));
                }
            }
        });
    ui.end_row();
}

fn camera_name(name: &str, language: Language) -> Option<&'static str> {
    Some(match name {
        Camera::FRONT => language.pick("Прямо", "Front"),
        "isometricLeftDown" => language.pick("Изометрия слева", "Isometric left down"),
        "isometricRightUp" => language.pick("Изометрия справа", "Isometric right up"),
        "isometricTopUp" => language.pick("Изометрия сверху", "Isometric top up"),
        "isometricBottomDown" => language.pick("Изометрия снизу", "Isometric bottom down"),
        "isometricOffAxis1Left" => language.pick("Вне осей, слева", "Off axis 1 left"),
        "isometricOffAxis2Right" => language.pick("Вне осей, справа", "Off axis 2 right"),
        "obliqueTopRight" => language.pick("Наклон вправо вверх", "Oblique top right"),
        "obliqueTopLeft" => language.pick("Наклон влево вверх", "Oblique top left"),
        "perspectiveLeft" => language.pick("Перспектива слева", "Perspective left"),
        "perspectiveRight" => language.pick("Перспектива справа", "Perspective right"),
        "perspectiveRelaxed" => language.pick("Перспектива лёжа", "Perspective relaxed"),
        _ => return None,
    })
}
