//! Размер, поворот, обрезка и положение рисунка, диаграммы и фигуры.
use super::layout::{field, send};
use crate::request::Request;
use egui::Ui;
use ro_i18n::Language;
use ro_view_kit::{Icon, illustrated};
use ro_writer::{Float, ImageWrap, LayoutEdit as E, WriterSession};

pub(crate) fn show(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let (doc, s) = (session.model(), session.selection());
    let Some((w, h)) = doc.image_size(s) else {
        return;
    };
    let is_chart = doc.chart(s).is_some();
    let is_shape = doc.shape(s).is_some();
    super::heading(
        ui,
        match (is_chart, is_shape) {
            (true, _) => l.pick("Размер и положение диаграммы", "Chart size and position"),
            (_, true) => l.pick("Размер и положение фигуры", "Shape size and position"),
            _ => l.pick("Рисунок", "Picture"),
        },
    );
    let points = |size: f32| (size * 20.).round() as i32;
    super::super::grid(ui, "picture-size", |ui| {
        if let Some(n) = field(ui, l, l.pick("Ширина", "Width"), points(w), 20, 20) {
            send(out, E::ImageWidth(n));
        }
        if let Some(n) = field(ui, l, l.pick("Высота", "Height"), points(h), 20, 20) {
            send(out, E::ImageHeight(n));
        }
    });
    if !is_chart && !is_shape {
        ui.weak(l.pick("Пропорции сохраняются.", "Aspect ratio is preserved."));
    }
    if doc.can_replace_picture(s) {
        super::super::crop::replace(ui, l, out);
    }
    if let Some(look) = doc.picture_look(s) {
        let degrees = (look.rotation / 60_000) as i32;
        // Наклонённый рисунок сначала встаёт на ближайшую четверть.
        let straight = (degrees + 45) / 90 * 90;
        ui.horizontal_wrapped(|ui| {
            for (label, turn, icon) in [
                (
                    l.pick("Повернуть влево", "Rotate left"),
                    -90,
                    Icon::TurnLeft,
                ),
                (l.pick("Повернуть вправо", "Rotate right"), 90, Icon::Turn),
            ] {
                if ui.add(illustrated(icon, label)).clicked() {
                    send(out, E::TurnImage(straight + turn));
                }
            }
        });
        if let Some(sides) = super::super::crop::show(ui, l, look.shown_crop(), true) {
            send(out, E::CropImage(sides));
        }
        if let Some(value) = super::super::crop::correction(ui, l, look.correction) {
            send(out, E::CorrectImage(value));
        }
    }
    if let Some(current) = doc.image_wrap(s) {
        ui.label(l.pick("Положение", "Position"));
        ui.horizontal_wrapped(|ui| {
            let free = |is_behind| {
                let float = match current {
                    ImageWrap::Free(float) => float,
                    _ => Float::default(),
                };
                ImageWrap::Free(Float { is_behind, ..float })
            };
            for (mode, icon, label) in [
                (
                    ImageWrap::Inline,
                    Icon::InlineImage,
                    l.pick("В строке", "Inline"),
                ),
                (ImageWrap::Left, Icon::ImageLeft, l.pick("Слева", "Left")),
                (
                    ImageWrap::Right,
                    Icon::ImageRight,
                    l.pick("Справа", "Right"),
                ),
                (
                    free(false),
                    Icon::ImageFront,
                    l.pick("Перед текстом", "In front of text"),
                ),
                (
                    free(true),
                    Icon::ImageBehind,
                    l.pick("За текстом", "Behind text"),
                ),
            ] {
                if ui
                    .add(illustrated(icon, label).selected(current == mode))
                    .clicked()
                    && current != mode
                {
                    send(out, E::WrapImage(mode));
                }
            }
        });
        if matches!(current, ImageWrap::Free(_)) {
            ui.weak(l.pick(
                "Объект перед текстом двигают указателем.",
                "Drag an object in front of the text to move it.",
            ));
        }
    }
}
