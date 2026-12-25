//! Перо и вид выбранной пометки PDF.

use egui::{DragValue, RichText, Slider, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::{Annotation, Body, MarkStyle};
use ro_pdf_view::Pen;
use ro_shell::Action;
use ro_view_kit::{Icon, illustrated};

use super::heading;
use crate::request::Request;
use crate::swatches;

/// Цвет и толщина линии, пока перо в руке.
pub(super) fn pen(ui: &mut Ui, language: Language, pen: &mut Pen) {
    heading(ui, language.pick("Перо", "Pen"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(illustrated(Icon::Pen, language.pick("Рисовать", "Draw")).selected(!pen.erasing()))
            .clicked()
        {
            pen.set_eraser(false);
        }
        if ui
            .add(
                illustrated(Icon::Eraser, language.pick("Ластик", "Eraser"))
                    .selected(pen.erasing()),
            )
            .clicked()
        {
            pen.set_eraser(true);
        }
    });
    if pen.erasing() {
        ui.label(language.pick(
            "Нажмите на линию, чтобы удалить весь подсвеченный рисунок RustOffice. Объединённые штрихи удалятся вместе.",
            "Click a line to remove the entire highlighted RustOffice drawing, including grouped strokes.",
        ));
        ui.weak(language.pick(
            "Отмена вернёт рисунок. Escape закроет ластик.",
            "Undo restores the drawing. Escape exits the eraser.",
        ));
        return;
    }
    appearance(ui, language, pen);
    let hint = language.pick(
        "Ведите указателем по странице. Escape откладывает перо.",
        "Draw on the page. Escape puts the pen away.",
    );
    ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
}

/// Параметры пера общие у рисования от руки и по вершинам.
pub(super) fn appearance(ui: &mut Ui, language: Language, pen: &mut Pen) {
    if let Some(color) = swatches::plain(ui, language, 8) {
        pen.color = color;
    }
    let name = language.pick("Толщина, пт", "Width, pt");
    ui.add(
        Slider::new(&mut pen.width, 0.5..=12.0)
            .step_by(0.5)
            .text(name),
    );
    opacity(ui, language, pen);
    let [r, g, b] = pen.color;
    ui.weak(tr!(
        language,
        "Цвет линии #{r:02X}{g:02X}{b:02X}",
        "Line color #{r:02X}{g:02X}{b:02X}"
    ));
}

pub(super) fn opacity(ui: &mut Ui, language: Language, pen: &mut Pen) {
    ui.add(
        Slider::new(&mut pen.opacity, 1..=100)
            .suffix("%")
            .text(language.pick("Непрозрачность", "Opacity")),
    );
}

/// Цвет и кегль пометки, которую рисует приложение.
pub(super) fn style(ui: &mut Ui, language: Language, mark: &Annotation, output: &mut Vec<Request>) {
    let (has_color, has_size) = mark.free_style();
    let mut change = |style: MarkStyle| output.push(Request::Commit(Action::MarkStyle(style)));
    if let (Body::Text(text), true) = (&mark.body, has_size) {
        ui.horizontal(|ui| {
            let label = ui.label(language.pick("Кегль", "Font size"));
            let mut size = text.size;
            let field = DragValue::new(&mut size)
                .range(4.0..=144.0)
                .speed(0.25)
                .max_decimals(1);
            if ui.add(field).labelled_by(label.id).changed() {
                change(MarkStyle {
                    size: Some(size),
                    ..MarkStyle::default()
                });
            }
        });
    }
    if has_color && let Some(color) = swatches::plain(ui, language, 8) {
        change(MarkStyle {
            color: Some(color),
            ..MarkStyle::default()
        });
    }
}
