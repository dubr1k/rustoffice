//! В меню «⋯» доступны те же разделы и отметки, что в системной строке.
use super::{item, menu_item};
use crate::{library::Library, request::Request, start::files};
use egui::Ui;
use ro_i18n::Language;
use ro_shell::{
    Command, Window, catalog,
    menu::{self, Menu, Section, Visibility},
};

pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    window: &Window,
    library: &Library,
    output: &mut Vec<Request>,
) {
    ui.set_min_width(202.);
    item(ui, language, &Command::Palette, false, output);
    item(ui, language, &Command::Open, false, output);
    files::menu(ui, language, library, output);
    if let Some(source) = window.active().and_then(|tab| tab.source.as_ref()) {
        files::favorite_item(ui, language, &source.path, library, output);
    }
    ui.separator();
    let layout = menu::layout();
    for spec in &layout.bar {
        submenu(ui, language, window, spec, output);
    }
    ui.separator();
    submenu(ui, language, window, &layout.settings, output);
    item(ui, language, &Command::Updates, false, output);
    item(ui, language, &Command::Quit, false, output);
}

fn submenu(
    ui: &mut Ui,
    language: Language,
    window: &Window,
    spec: &Menu,
    output: &mut Vec<Request>,
) {
    let document = window.active().map(|tab| &tab.document);
    let enabled = |&i: &usize| catalog()[i].command.is_available(document);
    let active = spec
        .sections
        .iter()
        .any(|s| matches!(s, Section::Commands{indices,..} if indices.iter().any(enabled)));
    ui.add_enabled_ui(active, |ui| {
        ui.menu_button(spec.title.get(language), |ui| {
            ui.set_min_width(186.);
            // Меню «⋯» закреплено справа. На широком экране продолжаем
            // цепочку влево, иначе короткий список накроет первый столбец.
            let screen = ui.ctx().content_rect();
            let right = screen.right() - ui.max_rect().right();
            let left = ui.max_rect().left() - screen.left();
            let continue_left = right > 0. && left > right + 32.;
            for section in &spec.sections {
                let Section::Commands {
                    title,
                    indices,
                    visibility,
                } = section
                else {
                    ui.separator();
                    continue;
                };
                let mut draw = |ui: &mut Ui| {
                    if title.is_some() && continue_left {
                        ui.set_min_width(right + ui.spacing().item_spacing.x);
                    }
                    for &index in indices {
                        let entry = &catalog()[index];
                        let available = enabled(&index);
                        if !available && *visibility != Visibility::Always {
                            continue;
                        }
                        let checked = menu::checked(&entry.command, window);
                        if entry.command == Command::EditorTint {
                            tint_item(ui, language, checked, output);
                        } else {
                            menu_item(ui, language, entry, available, checked, output);
                        }
                    }
                };
                if let Some(title) = title {
                    let any = indices.iter().any(enabled);
                    if any || *visibility != Visibility::Context {
                        ui.add_enabled_ui(any, |ui| ui.menu_button(title.get(language), draw));
                    }
                } else {
                    draw(ui);
                }
            }
        });
    });
}

fn tint_item(ui: &mut Ui, language: Language, mut tint: bool, output: &mut Vec<Request>) {
    ui.separator();
    let label = super::hint(&Command::EditorTint, language, ui.ctx().os().is_mac());
    let response = ro_view_kit::menu_checkbox(ui, &mut tint, label)
        .on_hover_text(menu::TINT_HINT.get(language));
    if response.changed() {
        output.push(Command::EditorTint.into());
        ui.close();
    }
}
