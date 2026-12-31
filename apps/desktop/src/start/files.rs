//! Избранные и недавние файлы на начальном экране и в меню.

use std::path::Path;

use egui::{RichText, Sense, Ui, vec2};
use ro_documents::DocumentKind;
use ro_i18n::{Language, tr};
use ro_view_kit::{Icon, Kit, icon_button, paint_icon, toggle_button};

use crate::bar::kind_look;
use crate::library::{Known, Library, LibraryEdit};
use crate::request::Request;

/// Недавних в меню: остальные видны на начальном экране.
const IN_MENU: usize = 10;

#[derive(Clone, Default)]
struct Browser {
    favorites: bool,
    expanded: bool,
    query: String,
}

pub fn show(ui: &mut Ui, kit: &Kit, library: &Library, output: &mut Vec<Request>) {
    let l = kit.language;
    let recent = library.recent().count();
    let favorites = library.favorites().count();
    if recent + favorites == 0 && !library.is_paused {
        return;
    }
    let id = ui.scope_id().with("files");
    let mut state = ui.data(|d| d.get_temp::<Browser>(id)).unwrap_or_default();
    if favorites == 0 {
        state.favorites = false;
    }
    if recent == 0 && favorites > 0 && !library.is_paused {
        state.favorites = true;
    }
    let narrow = ui.available_width() < 465.;
    let limit = library.preview_rows();
    ui.add_space(13.);
    ui.horizontal(|ui| {
        let previous = state.favorites;
        for (is_favorite, title, n) in [
            (false, l.pick("Недавние", "Recent"), recent),
            (true, l.pick("Избранное", "Favorites"), favorites),
        ] {
            if n == 0 && (is_favorite || !library.is_paused) {
                continue;
            }
            let label = RichText::new(format!("{title}  {n}")).strong().size(15.);
            if favorites > 0 && (recent > 0 || library.is_paused) {
                ui.selectable_value(&mut state.favorites, is_favorite, label);
            } else {
                ui.label(label);
            }
        }
        if previous != state.favorites {
            state.expanded = false;
            state.query.clear();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let title = l.pick("Настроить список", "List settings");
            let button = icon_button(ui, Icon::Dots, title, true);
            crate::popover::show(ui, &button, Some(254.), |ui| {
                settings(ui, l, library, output)
            });
            let count = if state.favorites { favorites } else { recent };
            if count <= limit {
                state.expanded = false;
            }
            if !narrow && count > limit {
                super::disclosure(ui, l, &mut state.expanded, count);
            }
        });
    });
    let files: Vec<_> = if state.favorites {
        library.favorites().collect()
    } else {
        library.recent().collect()
    };
    if narrow && files.len() > limit {
        ui.horizontal(|ui| super::disclosure(ui, l, &mut state.expanded, files.len()));
    }
    if files.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.weak(l.pick("История приостановлена", "History paused"));
            if ui.button(l.pick("Возобновить", "Resume")).clicked() {
                output.push(Request::Library(LibraryEdit::Pause(false)));
            }
        });
    } else if state.expanded {
        ui.add(
            ro_view_kit::singleline(&mut state.query)
                .desired_width(f32::INFINITY)
                .char_limit(180)
                .hint_text(l.pick("Найти по имени или папке", "Search by name or folder")),
        );
        let query = state.query.trim().to_lowercase();
        let key = if state.favorites {
            "favorites"
        } else {
            "recent"
        };
        super::scroll_list(ui, key, |ui| {
            let mut shown = false;
            for file in files {
                if query.is_empty() || file.path.to_string_lossy().to_lowercase().contains(&query) {
                    row(ui, kit, file, true, output);
                    shown = true;
                }
            }
            if !shown {
                ui.weak(l.pick("Ничего не найдено", "No matches"));
            }
        });
    } else {
        state.query.clear();
        for file in files.into_iter().take(limit) {
            row(ui, kit, file, false, output);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

fn settings(ui: &mut Ui, l: Language, library: &Library, output: &mut Vec<Request>) {
    ui.strong(l.pick("Строк в свёрнутом списке", "Rows in compact view"));
    ui.horizontal(|ui| {
        for n in [2, 4, 6, 8] {
            if ui
                .selectable_label(library.preview_rows() == n, n.to_string())
                .clicked()
            {
                output.push(Request::Library(LibraryEdit::PreviewRows(n)));
                ui.close();
            }
        }
    });
    ui.separator();
    let mut kept = !library.is_paused;
    if ui
        .checkbox(
            &mut kept,
            l.pick("Запоминать открытые файлы", "Remember opened files"),
        )
        .changed()
    {
        output.push(Request::Library(LibraryEdit::Pause(!kept)));
        ui.close();
    }
    let clear = egui::Button::new(l.pick("Очистить недавние", "Clear recent files"));
    if ui
        .add_enabled(library.recent().next().is_some(), clear)
        .clicked()
    {
        output.push(Request::Library(LibraryEdit::Clear));
        ui.close();
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

pub(super) fn look(path: &Path) -> (Icon, ro_view_kit::KindColor) {
    let kind = crate::templates::kind(path);
    kind_look(kind.unwrap_or(DocumentKind::Writer))
}

// Для всех строк резервируем одну и ту же ширину под время. Иначе
// «2 дня назад» и «21 час назад» сдвигают соседний столбец папок.
const AGE_WIDTH: f32 = 120.;
const TEXT_LEFT: f32 = 44.;
const RIGHT: f32 = 8.;
const GAP: f32 = 16.;

fn text_space(width: f32) -> (f32, bool) {
    let available = (width - TEXT_LEFT - RIGHT).max(0.);
    let remaining = available - AGE_WIDTH - GAP;
    if remaining >= 260. {
        (remaining, true)
    } else {
        (available, false)
    }
}

#[test]
fn narrow_rows_prioritize_file_and_folder() {
    assert_eq!(text_space(600.), (412., true));
    assert_eq!(text_space(350.), (298., false));
    assert_eq!(text_space(40.), (0., false));
}

fn row(ui: &mut Ui, kit: &Kit, file: &Known, expanded: bool, output: &mut Vec<Request>) {
    let (language, colors) = (kit.language, kit.colors);
    let (icon, kind) = look(&file.path);
    let name = name(&file.path);
    let folder = file.path.parent().unwrap_or(Path::new(""));
    let folder = folder.display().to_string();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let width = (ui.available_width() - 2. * 32.).max(0.);
        let (space, show_age) = text_space(width);
        let stacked = expanded || space < 440.;
        let name_width = if stacked {
            space
        } else {
            (space * 0.55).floor()
        };
        let path_width = if stacked {
            space
        } else {
            space - name_width - GAP
        };
        let mut job = egui::text::LayoutJob::simple_singleline(
            name.clone(),
            ro_view_kit::control_font(ui, 15.),
            colors.text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_width);
        let title = ui.painter().layout_job(job);
        // Путь виден целиком, включая длинные имена каталогов без пробелов.
        let path = ui.painter().layout(
            folder.clone(),
            ro_view_kit::control_font(ui, 13.),
            colors.weak,
            path_width.max(1.),
        );
        let content_height = if stacked {
            title.size().y + 3. + path.size().y
        } else {
            title.size().y.max(path.size().y)
        };
        let height = (content_height + 10.).max(if stacked { 48. } else { 32. });
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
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
        let left = rect.left() + TEXT_LEFT;
        let mid = rect.center().y;
        let title_top = mid
            - if stacked {
                content_height
            } else {
                title.size().y
            } / 2.;
        let path_pos = if stacked {
            egui::pos2(left, title_top + title.size().y + 3.)
        } else {
            egui::pos2(left + name_width + GAP, mid - path.size().y / 2.)
        };
        let truncated = title.elided;
        painter.galley(egui::pos2(left, title_top), title, colors.text);
        painter.galley(path_pos, path, colors.weak);
        if show_age {
            painter.text(
                rect.right_center() - vec2(RIGHT, 0.),
                egui::Align2::RIGHT_CENTER,
                super::age(file.opened_at, language),
                ro_view_kit::control_font(ui, 13.),
                colors.weak,
            );
        }
        if response.clicked() {
            output.push(Request::OpenFile(file.path.clone()));
        }
        if truncated {
            response.on_hover_text(file.path.display().to_string());
        }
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
