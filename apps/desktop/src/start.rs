//! Начальный экран: новый документ, открытие файла и восстановление.

pub mod files;
pub mod templates;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Align2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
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
    library: &Library,
    own: &[PathBuf],
    output: &mut Vec<Request>,
) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(820.0);
                ui.add_space((ui.available_height() * 0.05).min(44.0));
                crate::brand::show(ui, true, kit.colors.is_dark);
                ui.add_space(16.0);
                // Карточки переносятся на новую строку в узком окне.
                let width = ui.available_width();
                let (columns, used) = grid(width);
                for kinds in DocumentKind::ALL.chunks(columns) {
                    ui.horizontal(|ui| {
                        ui.add_space(((width - used) / 2.0).max(0.0));
                        ui.spacing_mut().item_spacing.x = GAP;
                        for kind in kinds {
                            card(ui, kit, *kind, output);
                        }
                    });
                    ui.add_space(GAP);
                }
                if open_file(ui, kit, used).clicked() {
                    output.push(Command::Open.into());
                }
                if !drafts.is_empty() {
                    ui.add_space(28.0);
                    recovered(ui, kit, used, drafts, output);
                }
                files::show(ui, kit, library, output);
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

fn open_file(ui: &mut Ui, kit: &Kit, width: f32) -> egui::Response {
    let (language, colors) = (kit.language, kit.colors);
    let title = language.pick("Открыть файл…", "Open file…");
    let keys = shortcut(&Command::Open)
        .map(|keys| keys.label(ui.ctx().os().is_mac()))
        .unwrap_or_default();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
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

fn card(ui: &mut Ui, kit: &Kit, kind: DocumentKind, output: &mut Vec<Request>) {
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
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
    response.widget_info(|| {
        let title = format!("{title}, {note}");
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title)
    });
    background(ui, kit, rect, &response);
    let painter = ui.painter();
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

fn recovered(ui: &mut Ui, kit: &Kit, width: f32, drafts: &[Draft], output: &mut Vec<Request>) {
    let language = kit.language;
    ui.label(
        RichText::new(language.pick(
            "Несохранённые документы прошлого запуска",
            "Unsaved documents from the last run",
        ))
        .strong(),
    );
    ui.add_space(6.0);
    let row = egui::Layout::left_to_right(egui::Align::Center);
    let size = vec2(width, ui.spacing().interact_size.y);
    let stacked = width == CARD.x;
    for draft in drafts {
        let label = |ui: &mut Ui| {
            let title = format!("{} — {}", draft.title, age(draft.saved_at, language));
            ui.add(egui::Label::new(title).truncate());
        };
        if stacked {
            ui.allocate_ui_with_layout(size, row, label);
        }
        ui.allocate_ui_with_layout(size, row, |ui| {
            let actions = egui::Aligned::new(Align2::RIGHT_CENTER).id_salt(&draft.id);
            actions.show(ui, |ui| {
                if ui
                    .button(language.pick("Восстановить", "Recover"))
                    .clicked()
                {
                    output.push(Request::Restore(draft.clone()));
                }
                if ui.button(language.pick("Удалить", "Delete")).clicked() {
                    output.push(Request::Discard(draft.clone()));
                }
            });
            if !stacked {
                label(ui);
            }
        });
    }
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
