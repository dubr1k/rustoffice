//! Избранные и недавние файлы на начальном экране и в меню.

use std::path::Path;

use egui::{RichText, Sense, Ui, vec2};
use ro_documents::DocumentKind;
use ro_i18n::{Language, tr};
use ro_view_kit::{Icon, Kit, icon_button, paint_icon, toggle_button};

use crate::bar::kind_look;
use crate::library::{Known, Library, LibraryEdit};
use crate::request::Request;

const WIDTH: f32 = 720.0;
const ROW: f32 = 48.0;
/// Недавних в меню: остальные видны на начальном экране.
const IN_MENU: usize = 10;

pub fn show(ui: &mut Ui, kit: &Kit, library: &Library, output: &mut Vec<Request>) {
    let language = kit.language;
    let mut favorites = library.favorites().peekable();
    if favorites.peek().is_some() {
        ui.add_space(17.0);
        ui.label(
            RichText::new(language.pick("Избранное", "Favorites"))
                .size(17.0)
                .strong(),
        );
        ui.add_space(4.0);
        for file in favorites {
            row(ui, kit, file, output);
        }
    }
    let mut recent = library.recent().peekable();
    let has_recent = recent.peek().is_some();
    if !has_recent && !library.is_paused {
        return;
    }
    ui.add_space(17.0);
    ui.label(
        RichText::new(language.pick("Недавние", "Recent"))
            .size(17.0)
            .strong(),
    );
    ui.add_space(4.0);
    for file in recent {
        row(ui, kit, file, output);
    }
    ui.add_space(6.0);
    centered(ui, 24.0, |ui| {
        let mut is_kept = !library.is_paused;
        let title = language.pick("Запоминать открытые файлы", "Remember opened files");
        if ui.checkbox(&mut is_kept, title).changed() {
            output.push(Request::Library(LibraryEdit::Pause(!is_kept)));
        }
        let clear = egui::Button::new(language.pick("Очистить недавние", "Clear recent files"));
        if ui.add_enabled(has_recent, clear).clicked() {
            output.push(Request::Library(LibraryEdit::Clear));
        }
    });
}

/// Строка посередине окна.
fn centered(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().min(WIDTH);
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        ui.allocate_ui(vec2(width, height), |ui| {
            ui.horizontal(content);
        });
    });
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn look(path: &Path) -> (Icon, ro_view_kit::KindColor) {
    let kind = crate::templates::kind(path);
    kind_look(kind.unwrap_or(DocumentKind::Writer))
}

// В узком окне оставляем место имени и пути за счёт времени открытия.
fn text_space(width: f32, age: f32) -> (f32, bool) {
    let available = (width - 44.0 - 8.0).max(0.0);
    let remaining = available - age - 16.0;
    if remaining >= 260.0 {
        (remaining, true)
    } else {
        (available, false)
    }
}

#[test]
fn narrow_rows_prioritize_file_and_folder() {
    assert_eq!(text_space(600.0, 120.0), (412.0, true));
    assert_eq!(text_space(350.0, 120.0), (298.0, false));
    assert_eq!(text_space(40.0, 120.0), (0.0, false));
}

fn row(ui: &mut Ui, kit: &Kit, file: &Known, output: &mut Vec<Request>) {
    let (language, colors) = (kit.language, kit.colors);
    let (icon, kind) = look(&file.path);
    let name = name(&file.path);
    let folder = file.path.parent().unwrap_or(Path::new(""));
    let folder = folder.display().to_string();
    centered(ui, ROW, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let size = vec2(ui.available_width() - 2.0 * 32.0, ROW);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            let title = format!("{name}, {folder}");
            egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title)
        });
        let painter = ui.painter().with_clip_rect(rect);
        if response.hovered() || response.has_focus() {
            painter.rect_filled(rect, 6.0, colors.hover);
        }
        let mark =
            egui::Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(21.0, 21.0));
        paint_icon(&painter, mark, icon, colors.kind(kind));
        let age = super::age(file.opened_at, language);
        let age = painter.layout_no_wrap(age, ro_view_kit::control_font(ui, 13.0), colors.weak);
        let (room, show_age) = text_space(size.x, age.size().x);
        let line = |text: &str, font: egui::FontId, color: egui::Color32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            painter.layout_job(job)
        };
        let left = rect.left() + 44.0;
        let title = line(&name, ro_view_kit::control_font(ui, 16.0), colors.text);
        let below = line(&folder, ro_view_kit::control_font(ui, 13.5), colors.weak);
        let height = title.size().y + 3.0 + below.size().y;
        let top = rect.center().y - height / 2.0;
        let second = top + title.size().y + 3.0;
        painter.galley(egui::pos2(left, top), title, colors.text);
        painter.galley(egui::pos2(left, second), below, colors.weak);
        if show_age {
            let at = rect.right_center() - vec2(age.size().x + 8.0, age.size().y / 2.0);
            painter.galley(at, age, colors.weak);
        }
        if response.clicked() {
            output.push(Request::OpenFile(file.path.clone()));
        }
        response.on_hover_text(file.path.display().to_string());
        let title = favorite_title(&name, file.is_favorite, language);
        if toggle_button(ui, Icon::Star, &title, file.is_favorite).clicked() {
            let edit = LibraryEdit::Favorite(file.path.clone(), !file.is_favorite);
            output.push(Request::Library(edit));
        }
        let title = tr!(
            language,
            "Убрать «{name}» из списка",
            "Remove “{name}” from the list"
        );
        if icon_button(ui, Icon::Close, &title, true).clicked() {
            output.push(Request::Library(LibraryEdit::Forget(file.path.clone())));
        }
    });
}

fn favorite_title(name: &str, is_favorite: bool, language: Language) -> String {
    match is_favorite {
        true => tr!(
            language,
            "Убрать «{name}» из избранного",
            "Remove “{name}” from favorites"
        ),
        false => tr!(
            language,
            "Добавить «{name}» в избранное",
            "Add “{name}” to favorites"
        ),
    }
}

/// Вложенное меню с избранными и недавними файлами.
pub fn menu(ui: &mut Ui, language: Language, library: &Library, output: &mut Vec<Request>) {
    let favorites: Vec<&Known> = library.favorites().take(IN_MENU).collect();
    let recent: Vec<&Known> = library.recent().take(IN_MENU).collect();
    if favorites.is_empty() && recent.is_empty() {
        return;
    }
    ui.menu_button(language.pick("Недавние", "Recent"), |ui| {
        ui.set_max_width(360.0);
        for (index, files) in [&favorites, &recent].into_iter().enumerate() {
            if index > 0 && !favorites.is_empty() && !recent.is_empty() {
                ui.separator();
            }
            for file in files {
                let button = egui::Button::new(name(&file.path)).truncate();
                let response = ui
                    .add(button)
                    .on_hover_text(file.path.display().to_string());
                if response.clicked() {
                    output.push(Request::OpenFile(file.path.clone()));
                    ui.close();
                }
            }
        }
    });
}

/// Отметка «избранное» для открытого файла.
pub fn favorite_item(
    ui: &mut Ui,
    language: Language,
    path: &Path,
    library: &Library,
    output: &mut Vec<Request>,
) {
    let is_on = library.is_favorite(path);
    let title = language.pick("В избранном", "In favorites");
    if ui.selectable_label(is_on, title).clicked() {
        let edit = LibraryEdit::Favorite(path.to_owned(), !is_on);
        output.push(Request::Library(edit));
        ui.close();
    }
}
