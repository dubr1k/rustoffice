//! Измерение отрезка и контура по точкам чертежа на текущем листе.

use egui::{Button, Key, Ui};
use ro_i18n::{Language, Localize, tr};
use ro_pdf::{EditError, PdfSession};
use ro_pdf_view::{MAX_VERTICES, MeasureTool, MeasureUnit, Measurement};
use ro_shell::Action;
use ro_view_kit::Kit;

use super::heading;
use crate::request::Request;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &PdfSession,
    ruler: &mut Measurement,
    output: &mut Vec<Request>,
) -> bool {
    let l = kit.language;
    if ruler.tool().is_none() {
        if ui
            .button(l.pick("Измерить на чертеже", "Measure drawing"))
            .clicked()
        {
            ruler.select(Some(MeasureTool::Distance));
            output.push(Request::FocusDocument);
            return true;
        }
        return session.model().read_only.is_none() && super::polygon::start(ui, l, ruler, output);
    }
    heading(ui, l.pick("Измерения", "Measurements"));
    ui.horizontal_wrapped(|ui| {
        for (tool, name) in [
            (MeasureTool::Distance, l.pick("Расстояние", "Distance")),
            (MeasureTool::Contour, l.pick("Контур", "Contour")),
            (MeasureTool::Calibrate, l.pick("Калибровка", "Calibrate")),
        ] {
            if ui
                .selectable_label(ruler.tool() == Some(tool), name)
                .clicked()
            {
                ruler.select(Some(tool));
                output.push(Request::FocusDocument);
            }
        }
    });
    let label = |unit| match unit {
        MeasureUnit::Millimeter => l.pick("мм", "mm"),
        MeasureUnit::Centimeter => l.pick("см", "cm"),
        MeasureUnit::Meter => l.pick("м", "m"),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(l.pick("Единицы", "Units"));
        for unit in [
            MeasureUnit::Millimeter,
            MeasureUnit::Centimeter,
            MeasureUnit::Meter,
        ] {
            ui.selectable_value(&mut ruler.unit, unit, label(unit));
        }
    });
    let unit = label(ruler.unit);
    if let Some(scale) = ruler.suggested_scale(session)
        && (ruler.ratio() - f64::from(scale)).abs() > 0.00001
        && ui
            .button(tr!(
                l,
                "Применить с листа 1 : {scale}",
                "Use sheet scale 1 : {scale}"
            ))
            .on_hover_text(l.pick(
                "Нашли подпись масштаба. Проверьте её и размер бумаги перед измерением.",
                "Found a scale label. Check it and the paper size before measuring.",
            ))
            .clicked()
    {
        ruler.use_sheet_scale(session);
    }
    let ratio = number(l, ruler.ratio());
    ui.label(tr!(
        l,
        "Масштаб листа 1 : {ratio}",
        "Sheet scale 1 : {ratio}"
    ));
    let count = ruler.count();
    let mut label = None;
    match ruler.tool() {
        Some(MeasureTool::Calibrate) => calibration(ui, kit, ruler, unit, output),
        Some(MeasureTool::Contour) => {
            if count == MAX_VERTICES {
                ui.colored_label(
                    kit.colors.warning,
                    tr!(
                        l,
                        "Достигнут предел в {count} точек.",
                        "Reached the limit of {count} points."
                    ),
                );
            } else {
                ui.label(l.pick(
                    "Щёлкайте по вершинам по порядку. Контур замкнётся автоматически.",
                    "Click the vertices in order. The contour closes automatically.",
                ));
            }
            if let Some((perimeter, area)) = ruler.contour() {
                let perimeter = number(l, perimeter);
                ui.strong(tr!(
                    l,
                    "Периметр {perimeter} {unit}",
                    "Perimeter {perimeter} {unit}"
                ));
                if let Some(area) = area {
                    let area = number(l, area);
                    ui.strong(tr!(l, "Площадь {area} {unit}²", "Area {area} {unit}²"));
                    label = Some(tr!(
                        l,
                        "P = {perimeter} {unit}, S = {area} {unit}²",
                        "P = {perimeter} {unit}, A = {area} {unit}²"
                    ));
                } else {
                    ui.colored_label(
                        kit.colors.warning,
                        l.pick(
                            "Контур пересекает себя или вырожден. Проверьте вершины.",
                            "The contour crosses itself or has zero area. Check the vertices.",
                        ),
                    );
                }
            }
        }
        Some(MeasureTool::Distance) => {
            if let Some(value) = ruler.distance() {
                let value = number(l, value);
                ui.strong(tr!(l, "Длина {value} {unit}", "Length {value} {unit}"));
                label = Some(format!("{value} {unit}"));
                ui.weak(l.pick(
                    "Следующий щелчок начнёт новый отрезок.",
                    "Click again to start a new segment.",
                ));
            } else {
                ui.label(l.pick(
                    "Щёлкните по началу и концу отрезка.",
                    "Click the start and end of a segment.",
                ));
            }
        }
        Some(MeasureTool::Polygon) | None => (),
    }
    if let Some(label) = label {
        stamp(ui, kit, session, ruler, label, output);
    }
    ui.label(tr!(
        l,
        "Точек на листе — {count}",
        "Points on sheet — {count}"
    ));
    ui.horizontal_wrapped(|ui| {
        let back = Button::new(l.pick("Убрать точку", "Remove point"));
        if ui.add_enabled(count > 0, back).clicked() {
            ruler.remove_point();
        }
        let clear = Button::new(l.pick("Очистить", "Clear"));
        if ui.add_enabled(count > 0, clear).clicked() {
            ruler.clear();
        }
        if ui
            .button(l.pick("Сбросить масштаб", "Reset scale"))
            .clicked()
        {
            ruler.reset();
        }
    });
    ui.weak(l.pick(
        "Калибровка временная и действует только на этом листе. «Очистить» убирает точки линейки. Нанесённые размеры остаются в PDF.",
        "Calibration is temporary and applies to this sheet only. Clear removes the ruler points. Added dimensions remain in the PDF.",
    ));
    if ui
        .button(l.pick("Закончить измерения · Esc", "Finish measuring · Esc"))
        .clicked()
    {
        ruler.select(None);
        output.push(Request::FocusDocument);
    }
    true
}

fn stamp(
    ui: &mut Ui,
    kit: &Kit,
    session: &PdfSession,
    ruler: &Measurement,
    label: String,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    if session.model().read_only.is_some() {
        ui.weak(l.pick(
            "Документ доступен только для чтения. Нанести размер нельзя.",
            "This document is read-only. You can measure but cannot add a dimension.",
        ));
        return;
    }
    let index = session.selection().page;
    let Ok(page) = session.model().page(index) else {
        return;
    };
    let prepared = ruler.dimension(index, page, label);
    let button = Button::new(l.pick("Нанести размер на чертёж", "Add dimension to drawing"));
    let clicked = ui.add_enabled(prepared.is_ok(), button).clicked();
    match prepared {
        Ok(dimension) => {
            ui.weak(l.pick(
                "В PDF появятся линии и отдельная надпись. Отмена уберёт их вместе. Смена масштаба линейки не изменит надпись.",
                "Adds lines and a separate text label to the PDF. Undo removes both. Recalibration leaves the label unchanged.",
            ));
            if clicked {
                output.push(Request::Commit(Action::MarkDimension(
                    index,
                    Box::new(dimension),
                )));
                output.push(Request::FocusDocument);
            }
        }
        Err(error) => {
            let reason = match error {
                EditError::InvalidRegion => l.pick(
                    "Проверьте точки на текущем листе. Оставьте у края место для толщины линии.",
                    "Check the points on the current sheet. Allow room at the edge for the line width.",
                ).to_owned(),
                EditError::TextTooLong => l.pick(
                    "На листе нет места для подписи рядом с линиями. Попробуйте другие единицы.",
                    "No room for a label beside the lines. Try a different unit.",
                ).to_owned(),
                other => other.localize(l),
            };
            ui.colored_label(kit.colors.warning, reason);
        }
    }
}

fn calibration(
    ui: &mut Ui,
    kit: &Kit,
    ruler: &mut Measurement,
    unit: &str,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    ui.label(l.pick(
        "Отметьте две точки с известным расстоянием между ними.",
        "Click two points a known distance apart.",
    ));
    let name = tr!(l, "Известная длина, {unit}", "Known length, {unit}");
    ui.label(&name);
    let edit = ro_view_kit::singleline(&mut ruler.reference)
        .char_limit(32)
        .desired_width(140.);
    let field = ui.add(edit).accessible_name(name);
    let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let valid = ruler.can_calibrate();
    if ruler.count() == 2 && !valid && !ruler.reference.is_empty() {
        ui.colored_label(
            kit.colors.warning,
            l.pick(
                "Введите положительное конечное число.",
                "Enter a finite positive number.",
            ),
        );
    }
    let apply = Button::new(l.pick("Задать масштаб", "Set scale"));
    if ui.add_enabled(valid, apply).clicked() || (enter && valid) {
        ruler.calibrate();
        output.push(Request::FocusDocument);
    }
}

fn number(language: Language, value: f64) -> String {
    let result = if (0.001..1e8).contains(&value) {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        format!("{value:.3e}")
    };
    match language {
        Language::Russian => result.replace('.', ","),
        Language::English => result,
    }
}
