//! Структура всего проекта LaTeX в левой панели.

use egui::{Label, RichText, ScrollArea, Sense, Ui};
use ro_i18n::Language;
use ro_latex_files::Tree;

use crate::request::Request;

/// Больше разделов список не показывает.
const ROWS: usize = 5000;

/// Выбор между структурой файла и проекта. `true` — показан проект.
pub fn choice(ui: &mut Ui, language: Language, is_whole: &mut bool) -> bool {
    ui.horizontal_wrapped(|ui| {
        let choices = [
            (true, language.pick("Проект", "Project")),
            (false, language.pick("Файл", "File")),
        ];
        for (value, name) in choices {
            if ui
                .add(
                    egui::Button::new(name)
                        .frame_when_inactive(false)
                        .selected(*is_whole == value),
                )
                .clicked()
            {
                *is_whole = value;
            }
        }
    });
    *is_whole
}

pub fn show(ui: &mut Ui, language: Language, tree: &Tree, output: &mut Vec<Request>) {
    let headings = tree.project.headings();
    if headings.is_empty() {
        ui.weak(language.pick("В проекте нет разделов.", "The project has no sections."));
        return;
    }
    let top = headings.iter().map(|one| one.level).min().unwrap_or(0);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut file = None;
            for heading in headings.iter().take(ROWS) {
                let place = &heading.place;
                if file != Some(place.file) {
                    file = Some(place.file);
                    ui.weak(&tree.project.files[place.file].path);
                }
                ui.horizontal(|ui| {
                    ui.add_space(f32::from(heading.level - top) * 12.0);
                    let mut text = RichText::new(&heading.title);
                    if place.file == tree.current {
                        text = text.strong();
                    }
                    let label = Label::new(text).truncate().sense(Sense::click());
                    if ui.add(label).clicked() {
                        output.push(Request::ShowPaper(place.file, place.range.start));
                    }
                });
            }
        });
}
