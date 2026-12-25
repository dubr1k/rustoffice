//! Одинаковые команды для картинки страницы и растрового штампа.

mod adjust;
mod frame;
#[cfg(test)]
mod tests;

use egui::{DragValue, Ui};
use ro_i18n::Language;
use ro_shell::Command;
use ro_view_kit::{Icon, illustrated};

use crate::clipboard::pdf::Task;
use crate::inspector::grid;
use crate::request::Request;

pub(super) struct Preview<'a> {
    pub page: &'a ro_pdf::Page,
    pub view: Option<&'a mut ro_pdf_view::PdfView>,
    pub editable: bool,
}

impl Preview<'_> {
    /// Используем готовую миниатюру страницы с пометками. В окно не попадают
    /// исходные пиксели за видимой рамкой листа и данные из зоны удаления.
    fn paint(&mut self, ui: &mut Ui, region: ro_pdf::Rect, area: egui::Rect) {
        let Some(view) = &mut self.view else { return };
        if self.page.may_hide_data(&region) {
            return;
        }
        let scale = area.width() / region.width;
        let size = egui::vec2(self.page.width, self.page.height) * scale;
        let start = area.min - egui::vec2(region.x, region.y) * scale;
        if !size.is_finite() || !start.is_finite() || size.max_elem() > 1_000_000. {
            return;
        }
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(area));
        view.thumbnail(ui, self.page, egui::Rect::from_min_size(start, size));
        ui.set_clip_rect(clip);
    }
}

pub(super) fn region(ui: &mut Ui, l: Language, output: &mut Vec<Request>) {
    let copy = l.pick("Копировать область как изображение", "Copy area as image");
    if ui.add(illustrated(Icon::Copy, copy)).clicked() {
        output.push(Request::PdfImage(Task::Copy));
    }
    if ui
        .add(illustrated(
            Icon::Save,
            l.pick("Сохранить область в PNG…", "Save area as PNG…"),
        ))
        .clicked()
    {
        output.push(Request::PdfImage(Task::Export));
    }
}

pub(super) fn angled(ui: &mut Ui, l: Language, output: &mut Vec<Request>) {
    if ui
        .add(illustrated(
            Icon::Copy,
            l.pick("Копировать с наклоном", "Copy with rotation"),
        ))
        .clicked()
    {
        output.push(Request::PdfImage(Task::CopyAsShown));
    }
    ui.weak(l.pick(
        "Обычное копирование снимает поворот целого рисунка. PNG и копия с наклоном сохраняют его вид на странице.",
        "Regular copy removes rotation from a fully visible picture. PNG and Copy with rotation preserve its angle on the page."
    ));
}

pub(super) fn tools(
    ui: &mut Ui,
    l: Language,
    preview: &mut Preview<'_>,
    rect: ro_pdf::Rect,
    output: &mut Vec<Request>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(illustrated(
                Icon::Copy,
                l.pick("Копировать изображение", "Copy image"),
            ))
            .clicked()
        {
            output.push(Command::Copy.into());
        }
        if ui
            .add(illustrated(
                Icon::Save,
                l.pick("Сохранить в PNG…", "Save as PNG…"),
            ))
            .clicked()
        {
            output.push(Request::PdfImage(Task::Export));
        }
    });
    ui.weak(l.pick(
        "В копию могут попасть края за рамкой обрезки.",
        "Cropped edges may be included.",
    ));
    if !preview.editable {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (clockwise, icon, name) in [
            (
                false,
                Icon::TurnLeft,
                l.pick("Повернуть влево", "Rotate left"),
            ),
            (true, Icon::Turn, l.pick("Повернуть вправо", "Rotate right")),
        ] {
            if ui.add(illustrated(icon, name)).clicked() {
                output.push(Request::PdfImage(Task::Rotate { clockwise }));
            }
        }
        if ui
            .add(illustrated(
                Icon::Image,
                l.pick("Заменить изображение…", "Replace image…"),
            ))
            .clicked()
        {
            output.push(Command::ReplaceImage.into());
        }
    });
    adjust::show(ui, l, output);
    ui.collapsing(l.pick("Обрезать изображение", "Crop image"), |ui| {
        // Внешний push_id различает документы, страницы и выбранные объекты.
        let size = (rect.width.to_bits(), rect.height.to_bits());
        let id = ui.scope_id().with(("crop margins", size));
        let mut draft = ui.data(|d| d.get_temp::<frame::Draft>(id)).unwrap_or_default();
        if draft.show(ui, rect, |ui, area| preview.paint(ui, rect, area)).is_some() {
            ui.weak(l.pick(
                "Протяните рамку. Потяните за середину, чтобы сдвинуть её, или за край, чтобы изменить размер.",
                "Draw a frame. Drag the center to move it or the edges to resize it.",
            ));
        } else {
            ui.weak(l.pick(
                "Изображение слишком узкое для схемы. Задайте поля в процентах.",
                "The image is too narrow for a diagram. Enter margins as percentages.",
            ));
        }
        margins(ui, l, &mut draft, output);
        ui.data_mut(|d| d.insert_temp(id, draft));
    });
}

fn margins(ui: &mut Ui, l: Language, draft: &mut frame::Draft, output: &mut Vec<Request>) {
    let names = [
        l.pick("Слева", "Left"),
        l.pick("Сверху", "Top"),
        l.pick("Справа", "Right"),
        l.pick("Снизу", "Bottom"),
    ];
    grid(ui, "crop margins", |ui| {
        for (i, name) in names.into_iter().enumerate() {
            let label = ui.label(name);
            let limit = 99 - draft.sides[(i + 2) % 4];
            let field = DragValue::new(&mut draft.sides[i])
                .range(0..=limit)
                .suffix(" %");
            if ui.add(field).labelled_by(label.id).changed() {
                ui.ctx().request_repaint();
            }
            ui.end_row();
        }
    });
    ui.weak(l.pick(
        "Обрезка не защищает скрытые данные. Для этого используйте удаление областей.",
        "Cropping does not protect hidden data. Use redaction for that.",
    ));
    ui.horizontal_wrapped(|ui| {
        let apply = illustrated(Icon::Crop, l.pick("Применить обрезку", "Apply crop"));
        let reset = illustrated(Icon::Undo, l.pick("Сбросить рамку", "Reset frame"));
        let changed = draft.sides != [0; 4];
        if ui.add_enabled(changed, apply).clicked() {
            output.push(Request::PdfImage(Task::Crop(draft.sides)));
            *draft = frame::Draft::default();
        }
        if ui.add_enabled(changed, reset).clicked() {
            *draft = frame::Draft::default();
        }
    });
}
