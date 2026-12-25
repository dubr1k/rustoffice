//! Настройки относятся только к выбранному изображению. До подтверждения
//! не запускаем фоновую работу и не добавляем запись в историю документа.

use egui::{Button, DragValue, Ui};
use ro_i18n::Language;

use super::{Request, Task};

#[derive(Clone, Copy)]
struct Draft {
    degrees: f32,
    opacity: u8,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            degrees: 0.,
            opacity: 100,
        }
    }
}

pub(super) fn show(ui: &mut Ui, l: Language, output: &mut Vec<Request>) {
    let title = l.pick("Угол и непрозрачность", "Angle and opacity");
    ui.collapsing(title, |ui| {
        let id = ui.scope_id().with("pdf image adjustment");
        let mut draft = ui.data(|d| d.get_temp::<Draft>(id)).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let name = ui.label(l.pick("Угол", "Angle"));
            let edit = DragValue::new(&mut draft.degrees)
                .range(-180.0..=180.0)
                .speed(0.1)
                .max_decimals(1)
                .suffix("°");
            ui.add(edit).labelled_by(name.id);
            for (angle, label) in [(-45., "−45°"), (0., "0°"), (45., "+45°")] {
                if ui.button(label).clicked() {
                    draft.degrees = angle;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let title = ui.label(l.pick("Непрозрачность", "Opacity"));
            let edit = DragValue::new(&mut draft.opacity).range(1..=100).suffix(" %");
            ui.add(edit).labelled_by(title.id);
        });
        ui.weak(l.pick(
            "От −180° до +180°. Положительный угол поворачивает вправо. 100 % сохраняет текущую непрозрачность.",
            "From −180° to +180°. Positive angles rotate clockwise. 100% keeps the current opacity.",
        ));
        ui.weak(l.pick(
            "В PNG попадёт весь растр, включая скрытые края. Сглаживание при наклоне может снизить чёткость. Если нужно, картинка уменьшится до размеров страницы.",
            "Converts the whole bitmap to PNG, including hidden edges. Smoothing may reduce sharpness. The image shrinks to fit the page if needed.",
        ));
        let tenths = (draft.degrees * 10.).round() as i16;
        let changed = draft.degrees.is_finite() && (tenths != 0 || draft.opacity != 100);
        ui.horizontal_wrapped(|ui| {
            let apply = Button::new(l.pick("Применить к изображению", "Apply to image"));
            let reset = Button::new(l.pick("Сбросить", "Reset"));
            if ui.add_enabled(changed, apply).clicked() {
                output.push(Request::PdfImage(Task::Adjust {
                    tenths,
                    opacity: draft.opacity,
                }));
                draft = Draft::default();
            }
            if ui.add_enabled(changed, reset).clicked() {
                draft = Draft::default();
            }
        });
        ui.data_mut(|d| d.insert_temp(id, draft));
    });
}

#[test]
fn angle_request_only_after_apply() {
    use ro_stage::{Stage, click};
    let mut stage = Stage::new(340., 520.);
    let mut output = Vec::new();
    let mut show = |ui: &mut Ui| show(ui, Language::English, &mut output);
    stage.frame(Vec::new(), &mut show);
    for title in [
        "Angle and opacity",
        "+45°",
        "Reset",
        "−45°",
        "Apply to image",
    ] {
        let at = stage
            .find(title)
            .unwrap_or_else(|| panic!("{title}: {}", stage.text()))
            .center();
        stage.frame(click(at.x, at.y), &mut show);
        stage.frame(Vec::new(), &mut show);
        stage.frame(Vec::new(), &mut show);
    }
    assert!(matches!(
        output.as_slice(),
        [Request::PdfImage(Task::Adjust {
            tenths: -450,
            opacity: 100
        })]
    ));
}
