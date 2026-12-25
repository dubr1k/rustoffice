use egui::{DragValue, Ui};
use ro_i18n::Language;
use ro_view_kit::{Icon, illustrated};
use ro_writer::shapes::Correction;

/// Обрезка каждой стороны в процентах.
pub(crate) fn show(ui: &mut Ui, l: Language, known: [i32; 4], extend: bool) -> Option<[i32; 4]> {
    let mut change = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(l.pick("Обрезка", "Crop")).on_hover_text(l.pick(
            "Удерживайте Option (Alt) и потяните маркер выбранного рисунка на холсте.",
            "Hold Option (Alt) and drag a handle of the selected picture on the canvas.",
        ));
        if ui
            .add_enabled(
                known != [0; 4],
                illustrated(
                    Icon::Image,
                    l.pick("Показать целиком", "Show whole picture"),
                ),
            )
            .clicked()
        {
            change = Some([0; 4]);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.weak(l.pick("Со всех сторон", "All sides"));
        for percent in [5, 10, 15] {
            let sides = [percent * 1000; 4];
            if ui
                .selectable_label(known == sides, format!("{percent} %"))
                .clicked()
                && known != sides
            {
                change = Some(sides);
            }
        }
    });
    let labels = [
        l.pick("Слева", "Left"),
        l.pick("Сверху", "Top"),
        l.pick("Справа", "Right"),
        l.pick("Снизу", "Bottom"),
    ];
    super::grid(ui, "picture-crop", |ui| {
        for (side, label) in labels.into_iter().enumerate() {
            let opposite = f64::from(known[(side + 2) % 4]) / 1000.;
            let range = if extend {
                -100.0..=(95. - opposite).clamp(-100., 95.)
            } else {
                0.0..=(99.999 - opposite).clamp(0., 99.999)
            };
            if let Some(value) = field(ui, label, known[side], range) {
                let mut crop = known;
                crop[side] = value;
                change = Some(crop);
            }
        }
    });
    change
}

fn field(
    ui: &mut Ui,
    label: &str,
    known: i32,
    range: std::ops::RangeInclusive<f64>,
) -> Option<i32> {
    let name = ui.label(label);
    let draft = name.id.with("crop-drag");
    let mut percent = ui
        .data(|d| d.get_temp::<f64>(draft))
        .unwrap_or_else(|| f64::from(known) / 1000.);
    let response = ui
        .add(
            DragValue::new(&mut percent)
                .range(range)
                .custom_parser(|v| {
                    v.trim()
                        .trim_end_matches('%')
                        .trim()
                        .replace(',', ".")
                        .parse()
                        .ok()
                })
                .clamp_existing_to_range(false)
                .speed(0.5)
                .max_decimals(3)
                .suffix(" %")
                .update_while_editing(false),
        )
        .labelled_by(name.id);
    ui.end_row();
    // До отпускания мыши меняем лишь поле, чтобы один жест отменялся одним шагом.
    ui.data_mut(|d| {
        if response.dragged() {
            d.insert_temp(draft, percent);
        } else {
            d.remove::<f64>(draft);
        }
    });
    let value = (percent * 1000.0).round() as i32;
    // Округление при показе не считается правкой.
    let is_new = value != known;
    let is_done = response.drag_stopped()
        || response.lost_focus()
        || (response.changed() && !response.dragged());
    if is_new && is_done && (response.changed() || response.drag_stopped()) {
        Some(value)
    } else {
        None
    }
}

pub(crate) fn correction(ui: &mut Ui, l: Language, known: Correction) -> Option<Correction> {
    let mut next = known;
    super::grid(ui, "picture-correction", |ui| {
        if let Some(value) = field(
            ui,
            l.pick("Яркость", "Brightness"),
            known.brightness,
            -100.0..=100.0,
        ) {
            next.brightness = value;
        }
        if let Some(value) = field(
            ui,
            l.pick("Контраст", "Contrast"),
            known.contrast,
            -100.0..=100.0,
        ) {
            next.contrast = value;
        }
    });
    if ui
        .add_enabled(
            known != Correction::default(),
            illustrated(
                Icon::Undo,
                l.pick("Сбросить коррекцию", "Reset adjustments"),
            ),
        )
        .clicked()
    {
        next = Correction::default();
    }
    (known != next).then_some(next)
}

pub(crate) fn replace(ui: &mut Ui, l: Language, out: &mut Vec<crate::request::Request>) {
    use ro_writer::shapes::PictureFit;
    ui.menu_button(
        l.pick("Заменить рисунок…", "Replace picture…"),
        |ui| {
            for (fit, icon, title) in [
                (
                    PictureFit::Keep,
                    Icon::Crop,
                    l.pick("Сохранить обрезку", "Keep crop"),
                ),
                (
                    PictureFit::Fit,
                    Icon::Image,
                    l.pick("Вписать целиком", "Fit entire picture"),
                ),
                (
                    PictureFit::Fill,
                    Icon::Frame,
                    l.pick("Заполнить рамку", "Fill frame"),
                ),
            ] {
                if ui.add(illustrated(icon, title)).clicked() {
                    out.push(crate::request::Request::ReplacePicture(fit));
                    ui.close();
                }
            }
        },
    );
}
