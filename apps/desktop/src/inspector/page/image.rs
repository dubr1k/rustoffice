//! Одинаковые команды для картинки страницы и растрового штампа.

use egui::{Button, DragValue, Ui};
use ro_i18n::Language;
use ro_shell::Command;

use crate::clipboard::pdf::Task;
use crate::inspector::grid;
use crate::request::Request;

pub(super) fn region(ui: &mut Ui, l: Language, output: &mut Vec<Request>) {
    let copy = l.pick("Копировать область как изображение", "Copy area as image");
    if ui.button(copy).clicked() {
        output.push(Request::PdfImage(Task::Copy));
    }
    if ui
        .button(l.pick("Сохранить область в PNG…", "Save area as PNG…"))
        .clicked()
    {
        output.push(Request::PdfImage(Task::Export));
    }
}

pub(super) fn tools(ui: &mut Ui, l: Language, editable: bool, output: &mut Vec<Request>) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(l.pick("Копировать изображение", "Copy image"))
            .clicked()
        {
            output.push(Command::Copy.into());
        }
        if ui
            .button(l.pick("Сохранить в PNG…", "Save as PNG…"))
            .clicked()
        {
            output.push(Request::PdfImage(Task::Export));
        }
    });
    ui.weak(l.pick(
        "Копируется всё изображение, включая части за рамкой обрезки.",
        "Copies the full bitmap, including portions outside the frame.",
    ));
    if !editable {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (clockwise, name) in [
            (false, l.pick("Повернуть влево", "Rotate left")),
            (true, l.pick("Повернуть вправо", "Rotate right")),
        ] {
            if ui.button(name).clicked() {
                output.push(Request::PdfImage(Task::Rotate { clockwise }));
            }
        }
        if ui
            .button(l.pick("Заменить изображение…", "Replace image…"))
            .clicked()
        {
            output.push(Command::ReplaceImage.into());
        }
    });
    ui.collapsing(
        l.pick("Обрезать изображение", "Crop image"),
        |ui| {
            let id = ui.scope_id().with("crop margins");
            let mut sides = ui.data(|d| d.get_temp::<[u8; 4]>(id)).unwrap_or_default();
            let names = [
                l.pick("Слева", "Left"),
                l.pick("Сверху", "Top"),
                l.pick("Справа", "Right"),
                l.pick("Снизу", "Bottom"),
            ];
            grid(ui, "crop margins", |ui| {
                for (i, name) in names.into_iter().enumerate() {
                    let label = ui.label(name);
                    let limit = 99 - sides[(i + 2) % 4];
                    ui.add(DragValue::new(&mut sides[i]).range(0..=limit).suffix(" %"))
                        .labelled_by(label.id);
                    ui.end_row();
                }
            });
            ui.weak(l.pick(
                "Обрезка не защищает скрытые данные. Для этого используйте удаление областей.",
                "Cropping does not protect hidden data. Use redaction for that.",
            ));
            let apply = Button::new(l.pick("Применить обрезку", "Apply crop"));
            if ui.add_enabled(sides != [0; 4], apply).clicked() {
                output.push(Request::PdfImage(Task::Crop(sides)));
                sides = [0; 4];
            }
            ui.data_mut(|d| d.insert_temp(id, sides));
        },
    );
}
