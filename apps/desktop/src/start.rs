//! Начальный экран: новый документ, открытие файла и восстановление.

mod drafts;
pub mod files;
pub mod templates;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Align2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
use ro_documents::DocumentKind;
use ro_i18n::{Language, plural, tr};
use ro_shell::{Command, shortcut};
use ro_storage::Draft;
use ro_view_kit::{Icon, Kit, paint_icon};

use crate::bar::kind_look;
use crate::library::Library;
use crate::request::Request;

const CARD: egui::Vec2 = vec2(184.0, 108.0);

const GAP: f32 = 12.0;

fn grid(width: f32) -> (usize, f32) {
    let step = CARD.x + GAP;
    let columns = ((width + GAP) / step).floor().clamp(1.0, 3.0) as usize;
    (columns, columns as f32 * step - GAP)
}

#[test]
fn open_row_tracks_the_grid_across_breakpoints() {
    assert_eq!(grid(820.0), (3, 576.0));
    assert_eq!(grid(576.0), (3, 576.0));
    assert_eq!(grid(575.0), (2, 380.0));
    assert_eq!(grid(379.0), (1, 184.0));
}

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    drafts: &[Draft],
    busy: bool,
    library: &Library,
    own: &[PathBuf],
    output: &mut Vec<Request>,
) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                // set_max_width может также расширить дочерний Ui за края
                // узкого окна. Оставляем поля для прокрутки и фокуса.
                let width = (ui.available_width() - 24.).clamp(CARD.x, 820.);
                ui.set_max_width(width);
                let compact = !drafts.is_empty()
                    || library.recent().next().is_some()
                    || library.favorites().next().is_some()
                    || library.is_paused;
                let used = if compact {
                    ui.add_space(12.);
                    ui.allocate_ui_with_layout(
                        vec2(width.min(232.), 0.),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| crate::brand::show(ui, true, kit.colors.is_dark),
                    );
                    ui.add_space(7.);
                    width.min(784.)
                } else {
                    ui.add_space((ui.available_height() * 0.05).min(44.0));
                    crate::brand::show(ui, true, kit.colors.is_dark);
                    ui.add_space(16.0);
                    grid(width).1
                };
                ui.allocate_ui_with_layout(
                    vec2(used, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(used);
                        let columns = if compact {
                            if used >= 690. {
                                6
                            } else if used >= 355. {
                                3
                            } else if used >= 232. {
                                2
                            } else {
                                1
                            }
                        } else {
                            grid(width).0
                        };
                        let gap = if compact { 8. } else { GAP };
                        let tile = if compact {
                            vec2((used - (columns - 1) as f32 * gap) / columns as f32, 70.)
                        } else {
                            CARD
                        };
                        for kinds in DocumentKind::ALL.chunks(columns) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for kind in kinds {
                                    card(ui, kit, *kind, tile, output);
                                }
                            });
                            ui.add_space(if compact { 2. } else { GAP });
                        }
                        if open_file(ui, kit, used, compact).clicked() {
                            output.push(Command::Open.into());
                        }
                        drafts::show(ui, kit, drafts, busy, output);
                        files::show(ui, kit, library, output);
                    },
                );
                templates::show(ui, kit, own, output);
                ui.add_space(24.0);
            });
        });
}

fn background(ui: &Ui, kit: &Kit, rect: Rect, response: &egui::Response) {
    let colors = kit.colors;
    let is_lit = response.hovered() || response.has_focus();
    let painter = ui.painter();
    let fill = if is_lit { colors.hover } else { colors.raised };
    painter.rect_filled(rect, 10.0, fill);
    let stroke = match response.has_focus() {
        true => Stroke::new(2.0, colors.focus),
        false => Stroke::new(1.0, colors.border),
    };
    painter.rect_stroke(rect, 10.0, stroke, StrokeKind::Inside);
}

fn open_file(ui: &mut Ui, kit: &Kit, width: f32, compact: bool) -> egui::Response {
    let (language, colors) = (kit.language, kit.colors);
    let title = language.pick("Открыть файл…", "Open file…");
    let keys = shortcut(&Command::Open)
        .map(|keys| keys.label(ui.ctx().os().is_mac()))
        .unwrap_or_default();
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, if compact { 38. } else { 52. }), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::Button,
            true,
            format!("{title} {keys}"),
        )
    });
    background(ui, kit, rect, &response);
    let painter = ui.painter();
    let mark = Rect::from_center_size(rect.left_center() + vec2(28.0, 0.0), vec2(24.0, 24.0));
    paint_icon(painter, mark, Icon::Open, colors.text);
    painter.text(
        rect.left_center() + vec2(52.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        ro_view_kit::control_font(ui, 16.0),
        colors.text,
    );
    if width >= 280.0 {
        painter.text(
            rect.right_center() - vec2(18.0, 0.0),
            Align2::RIGHT_CENTER,
            keys,
            ro_view_kit::control_font(ui, 16.0),
            colors.weak,
        );
    }
    response.on_hover_text(language.pick(
        "Файл можно перетащить в окно.",
        "You can drop a file onto the window.",
    ))
}

fn card(ui: &mut Ui, kit: &Kit, kind: DocumentKind, size: egui::Vec2, output: &mut Vec<Request>) {
    let (language, colors) = (kit.language, kit.colors);
    let (icon, color) = kind_look(kind);
    // PDF не создают с нуля, его открывают.
    let (title, note, command) = match kind {
        DocumentKind::Writer => (
            language.pick("Документ", "Document"),
            "DOCX",
            Command::New(kind),
        ),
        DocumentKind::Sheets => (
            language.pick("Таблица", "Spreadsheet"),
            "XLSX",
            Command::New(kind),
        ),
        DocumentKind::Slides => (
            language.pick("Презентация", "Presentation"),
            "PPTX",
            Command::New(kind),
        ),
        DocumentKind::Markdown => ("Markdown", "MD", Command::New(kind)),
        DocumentKind::Latex => ("LaTeX", "TEX", Command::New(kind)),
        DocumentKind::Pdf => (
            language.pick("Открыть PDF", "Open a PDF"),
            "PDF",
            Command::Open,
        ),
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let title = format!("{title}, {note}");
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title)
    });
    background(ui, kit, rect, &response);
    let painter = ui.painter();
    if size != CARD {
        let mark = Rect::from_center_size(rect.center_top() + vec2(0., 22.), vec2(28., 28.));
        paint_icon(painter, mark, icon, colors.kind(color));
        painter.text(
            rect.center_bottom() - vec2(0., 18.),
            Align2::CENTER_CENTER,
            title,
            ro_view_kit::control_font(ui, 14.),
            colors.text,
        );
        if response
            .on_hover_text(format!("{title} · {note}"))
            .clicked()
        {
            output.push(command.into());
        }
        return;
    }
    let label = |text: &str, size, color| {
        painter.layout_no_wrap(text.to_owned(), ro_view_kit::control_font(ui, size), color)
    };
    let title = label(title, 16., colors.text);
    let note = label(note, 13., colors.weak);
    let height = 30. + 14. + title.size().y + 2. + note.size().y;
    let top = rect.center() - vec2(0., height / 2.);
    let mark = Rect::from_center_size(top + vec2(0., 15.), vec2(30., 30.));
    paint_icon(painter, mark, icon, colors.kind(color));
    let at = mark.center_bottom() + vec2(0., 14.);
    let below = at + vec2(0., title.size().y + 2.);
    painter.galley(at - vec2(title.size().x / 2., 0.), title, colors.text);
    painter.galley(below - vec2(note.size().x / 2., 0.), note, colors.weak);
    if response.clicked() {
        output.push(command.into());
    }
}

fn disclosure(ui: &mut Ui, l: Language, expanded: &mut bool, count: usize) {
    let title = if *expanded {
        l.pick("Свернуть ▴", "Collapse ▴").to_owned()
    } else {
        tr!(l, "Показать все ({count}) ▾", "Show all ({count}) ▾")
    };
    if ui.button(title).clicked() {
        *expanded = !*expanded;
    }
}

/// Длинный список прокручивается под неподвижной строкой управления.
fn scroll_list(ui: &mut Ui, key: &str, rows: impl FnOnce(&mut Ui)) {
    let height = (ui.ctx().content_rect().height() * 0.38).clamp(142., 366.);
    ScrollArea::vertical()
        .id_salt(key)
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, rows);
}

fn age(saved_at: u64, language: Language) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let seconds = now.map_or(0, |now| now.as_secs().saturating_sub(saved_at));
    let (count, russian, english) = match seconds {
        0..60 => {
            return language.pick("только что", "just now").to_owned();
        }
        60..3600 => (
            seconds / 60,
            ["минуту", "минуты", "минут"],
            ["minute", "minutes"],
        ),
        3600..86400 => (seconds / 3600, ["час", "часа", "часов"], ["hour", "hours"]),
        _ => (seconds / 86400, ["день", "дня", "дней"], ["day", "days"]),
    };
    let unit = plural(language, count, russian, english);
    tr!(language, "{count} {unit} назад", "{count} {unit} ago")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_is_worded_in_both_languages() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let before = |seconds: u64| now.as_secs() - seconds;
        assert_eq!(age(before(5), Language::Russian), "только что");
        assert_eq!(age(before(125), Language::Russian), "2 минуты назад");
        assert_eq!(age(before(3700), Language::English), "1 hour ago");
        assert_eq!(age(before(5 * 86_400), Language::Russian), "5 дней назад");
    }
}
