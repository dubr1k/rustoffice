//! Библиотеки и проекты, на которые ссылается код.

use egui::{RichText, ScrollArea, Ui};
use ro_i18n::Language;
use ro_macros::Project;

pub(super) fn show(ui: &mut Ui, language: Language, project: &Project) {
    let text = language.pick(
        "RustOffice не загружает эти библиотеки. Код, который к ним обращается, работать не будет.",
        "RustOffice does not load these libraries. Code that uses them will not work.",
    );
    ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for reference in &project.references {
                ui.add_space(6.0);
                let title = match reference.title.is_empty() {
                    true => &reference.name,
                    false => &reference.title,
                };
                let kind = reference.kind.name().get(language);
                let version = &reference.version;
                ui.label(RichText::new(format!("{title} {version}")).strong());
                let name = &reference.name;
                let mut about = format!("{kind}: {name}");
                if !reference.path.is_empty() {
                    about += &format!(" · {}", reference.path);
                }
                ui.add(egui::Label::new(RichText::new(about).weak()).wrap());
            }
        });
}
