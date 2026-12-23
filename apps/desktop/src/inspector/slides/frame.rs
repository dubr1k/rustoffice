//! Место, размер и поворот фигуры.

use egui::{DragValue, RichText, Ui};
use ro_i18n::Language;
use ro_shell::Action;
use ro_slides::Frame;

use crate::inspector::grid;
use crate::request::Request;
use crate::toolbar::fraction;

/// EMU в сантиметре.
const CENTIMETRE: f64 = 360_000.0;
/// Единиц поворота в градусе.
const DEGREE: f64 = 60_000.0;

/// Меняет одно свойство рамки.
type Change = fn(Frame, i64) -> Frame;

pub fn show(ui: &mut Ui, language: Language, frame: Frame, output: &mut Vec<Request>) {
    grid(ui, "frame", |ui| {
        let fields: [(&str, i64, f64, Change); 5] = [
            (
                language.pick("Слева, см", "Left, cm"),
                frame.x,
                CENTIMETRE,
                |frame, x| Frame { x, ..frame },
            ),
            (
                language.pick("Сверху, см", "Top, cm"),
                frame.y,
                CENTIMETRE,
                |frame, y| Frame { y, ..frame },
            ),
            (
                language.pick("Ширина, см", "Width, cm"),
                frame.width,
                CENTIMETRE,
                |frame, width| Frame {
                    width: width.max(1),
                    ..frame
                },
            ),
            (
                language.pick("Высота, см", "Height, cm"),
                frame.height,
                CENTIMETRE,
                |frame, height| Frame {
                    height: height.max(1),
                    ..frame
                },
            ),
            (
                language.pick("Поворот, °", "Rotation, °"),
                frame.rotation,
                DEGREE,
                |frame, rotation| Frame { rotation, ..frame },
            ),
        ];
        for (name, value, unit, change) in fields {
            ui.label(RichText::new(name).weak());
            let mut shown = value as f64 / unit;
            let before = shown;
            // Документ меняется в конце набора. С обновлением на ходу egui
            // счёл бы набранное устаревшим и вернул прежнее число.
            let field = DragValue::new(&mut shown)
                .update_while_editing(false)
                .speed(0.05)
                .max_decimals(2)
                .custom_formatter(|value, _| fraction(value, language))
                .custom_parser(|text| text.replace(',', ".").trim().parse().ok())
                .range(-1000.0..=1000.0);
            let field = ui.add(field);
            if (field.drag_stopped() || field.lost_focus()) && (shown - before).abs() > 0.004 {
                let frame = change(frame, (shown * unit).round() as i64);
                output.push(Request::Commit(Action::SetFrame(frame)));
            }
            ui.end_row();
        }
    });
}
