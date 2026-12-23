//! Место и размер выбранной пометки, строки или изображения PDF.

use egui::{DragValue, RichText, Ui};
use ro_i18n::Language;
use ro_pdf::{Annotation, AnnotationKind, Reach, Rect};
use ro_shell::Action;

use crate::inspector::grid;
use crate::request::Request;
use crate::toolbar::fraction;

/// Пунктов в сантиметре.
const CENTIMETRE: f32 = 72.0 / 2.54;

/// Что меняется в рамке.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Free {
    /// Только место.
    Corner,
    /// Место и размер.
    All,
    /// Место и размер с прежними пропорциями.
    Share,
}

pub(super) fn show(ui: &mut Ui, language: Language, mark: &Annotation, output: &mut Vec<Request>) {
    let reach = mark.reach();
    if reach == Reach::Fixed {
        let reason = language.pick(
            "Пометка нарисована в другой программе или уже сохранена, поэтому сдвинуть её нельзя.",
            "This annotation was drawn in another program or is already saved, so it cannot be moved.",
        );
        ui.add(egui::Label::new(RichText::new(reason).weak()).wrap());
        return;
    }
    let free = match (reach, mark.kind) {
        (Reach::Resize, AnnotationKind::Stamp) => Free::Share,
        (Reach::Resize, _) => Free::All,
        _ => Free::Corner,
    };
    fields(ui, language, mark.rect, free, output);
}

pub(super) fn fields(
    ui: &mut Ui,
    language: Language,
    rect: Rect,
    free: Free,
    output: &mut Vec<Request>,
) {
    let fields = [
        (language.pick("Слева, см", "Left, cm"), rect.x),
        (language.pick("Сверху, см", "Top, cm"), rect.y),
        (language.pick("Ширина, см", "Width, cm"), rect.width),
        (language.pick("Высота, см", "Height, cm"), rect.height),
    ];
    let count = if free == Free::Corner { 2 } else { 4 };
    grid(ui, "mark place", |ui| {
        for (index, (name, value)) in fields.into_iter().take(count).enumerate() {
            let label = ui.label(RichText::new(name).weak());
            let mut shown = value / CENTIMETRE;
            // Набранное входит в документ в конце набора, движение — сразу.
            let field = DragValue::new(&mut shown)
                .update_while_editing(false)
                .speed(0.05)
                .max_decimals(2)
                .custom_formatter(|value, _| fraction(value, language))
                .custom_parser(|text| text.replace(',', ".").trim().parse().ok())
                .range(0.0..=500.0);
            let field = ui.add(field).labelled_by(label.id);
            // Поле показывает сотые доли и само по себе место не меняет.
            if field.changed() && (shown - value / CENTIMETRE).abs() > 0.004 {
                let rect = changed(rect, free, index, shown * CENTIMETRE);
                output.push(Request::Commit(Action::PlaceMark {
                    rect,
                    is_step: true,
                }));
            }
            ui.end_row();
        }
    });
}

/// Рамка с одним новым числом. Изображение сохраняет пропорции.
fn changed(rect: Rect, free: Free, index: usize, value: f32) -> Rect {
    let share = |side: f32| match free {
        Free::Share if side > 0.0 => value / side,
        _ => 1.0,
    };
    match index {
        0 => Rect { x: value, ..rect },
        1 => Rect { y: value, ..rect },
        2 => Rect {
            width: value,
            height: rect.height * share(rect.width),
            ..rect
        },
        _ => Rect {
            width: rect.width * share(rect.height),
            height: value,
            ..rect
        },
    }
}
