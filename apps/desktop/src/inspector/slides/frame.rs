//! Место, размер и поворот фигуры.

use crate::buttons::pill;
use egui::{DragValue, RichText, Ui};
use ro_i18n::Language;
use ro_shell::Action;
use ro_slides::Frame;

use crate::inspector::grid;
use crate::request::Request;
use ro_slides::EMU_PER_POINT;
use ro_slides_view::CustomGuides;

/// EMU в сантиметре.
const CENTIMETRE: f64 = 360_000.0;
/// Единиц поворота в градусе.
const DEGREE: f64 = 60_000.0;

/// Меняет одно свойство рамки.
type Change = fn(Frame, i64) -> Frame;

pub fn show(ui: &mut Ui, language: Language, frame: Frame, output: &mut Vec<Request>) {
    let id = ui.scope_id().with("frame-points");
    let mut points = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut points,
            false,
            language.pick("Сантиметры", "Centimetres"),
        );
        ui.selectable_value(&mut points, true, language.pick("Пункты", "Points"));
    });
    ui.data_mut(|d| d.insert_temp(id, points));
    let unit = if points {
        EMU_PER_POINT as f64
    } else {
        CENTIMETRE
    };
    grid(ui, "frame", |ui| {
        let fields: [(&str, i64, f64, Change); 5] = [
            (
                if points {
                    language.pick("Слева, пт", "Left, pt")
                } else {
                    language.pick("Слева, см", "Left, cm")
                },
                frame.x,
                unit,
                |frame, x| Frame { x, ..frame },
            ),
            (
                if points {
                    language.pick("Сверху, пт", "Top, pt")
                } else {
                    language.pick("Сверху, см", "Top, cm")
                },
                frame.y,
                unit,
                |frame, y| Frame { y, ..frame },
            ),
            (
                if points {
                    language.pick("Ширина, пт", "Width, pt")
                } else {
                    language.pick("Ширина, см", "Width, cm")
                },
                frame.width,
                unit,
                |frame, width| Frame {
                    width: width.max(1),
                    ..frame
                },
            ),
            (
                if points {
                    language.pick("Высота, пт", "Height, pt")
                } else {
                    language.pick("Высота, см", "Height, cm")
                },
                frame.height,
                unit,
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
            let label = ui.label(RichText::new(name).weak());
            let draft = label.id.with((value, points));
            let mut shown = ui
                .data(|d| d.get_temp::<f64>(draft))
                .unwrap_or(value as f64 / unit);
            let limit = if unit == DEGREE {
                1000.
            } else {
                1000. * CENTIMETRE / unit
            };
            let field = ui
                .add(
                    number(&mut shown, language)
                        .range(-limit..=limit)
                        .clamp_existing_to_range(false),
                )
                .labelled_by(label.id);
            ui.data_mut(|d| {
                if field.dragged() {
                    d.insert_temp(draft, shown);
                } else {
                    d.remove::<f64>(draft);
                }
            });
            let next = change(frame, (shown * unit).round() as i64);
            if next != frame && (field.drag_stopped() || field.changed() && !field.dragged()) {
                output.push(Request::Commit(Action::SetFrame(next)));
            }
            ui.end_row();
        }
    });
}

fn exact(value: f64, l: Language) -> String {
    let s = format!("{value:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    match l {
        Language::Russian => s.replace('.', ","),
        Language::English => s.to_owned(),
    }
}

fn number(value: &mut f64, l: Language) -> DragValue<'_> {
    DragValue::new(value)
        .update_while_editing(false)
        .speed(0.05)
        .max_decimals(6)
        .custom_formatter(move |v, _| exact(v, l))
        .custom_parser(|s| {
            s.replace(',', ".")
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        })
}

pub(super) fn guides(ui: &mut Ui, l: Language, guides: &mut CustomGuides, width: i64, height: i64) {
    ui.collapsing(l.pick("Направляющие","Guides"),|ui|{
        ui.weak(l.pick("Только в этой вкладке. Удерживайте Option после начала движения для отключения привязки.","This tab only. Hold Option after starting the drag to bypass snapping."));
        for (vertical,n,title) in [(true,width,l.pick("Слева, пт","Left, pt")),(false,height,l.pick("Сверху, пт","Top, pt"))]{
            let limit=n as f64/EMU_PER_POINT as f64;
            let id=ui.scope_id().with(("guide",vertical));
            let mut value=ui.data(|d|d.get_temp::<f64>(id)).unwrap_or(limit/2.);
            ui.horizontal_wrapped(|ui|{
                let label=ui.label(title);
                ui.add(number(&mut value,l).range(0.0..=limit)).labelled_by(label.id);
                let exists=guides.lines().any(|(axis,v)|axis==vertical && (v-value).abs()<0.00001);
                if ui.add_enabled(!exists && guides.lines().count()<64,egui::Button::new(l.pick("Добавить","Add"))).clicked(){
                    guides.add(vertical,value);
                }
            });
            ui.data_mut(|d|d.insert_temp(id,value));
        }
        let mut remove=None;
        for (i,(vertical,n)) in guides.lines().enumerate(){
            let axis=if vertical{"X"}else{"Y"};
            ui.horizontal(|ui|{
                ui.label(format!("{axis} = {} {}",exact(n,l),l.pick("пт","pt")));
                if ui.add(pill(l.pick("Удалить","Remove"))).clicked(){remove=Some(i);}
            });
        }
        if let Some(i)=remove{guides.remove(i);}
    });
}

#[test]
fn point_and_centimetre_display_preserve_emu() {
    for unit in [CENTIMETRE, EMU_PER_POINT as f64, DEGREE] {
        for emu in [-1, 0, 1, 1234567, 25200000] {
            let s = exact(f64::from(emu) / unit, Language::Russian);
            let value = s.replace(',', ".").parse::<f64>().unwrap();
            assert_eq!((value * unit).round() as i32, emu);
        }
    }
}
