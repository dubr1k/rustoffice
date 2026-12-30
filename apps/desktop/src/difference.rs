//! Прежний и новый текст с отмеченными словами.

use egui::text::LayoutJob;
use egui::{Stroke, TextFormat, Ui, WidgetInfo};
use ro_ai_proposals::{PieceKind, compare_words};
use ro_view_kit::Kit;

/// Соседние удалённые и вставленные слова не должны сливаться. Показываем
/// две целые версии, чтобы их можно было прочесть и без цветовых различий.
pub fn show(ui: &mut Ui, kit: &Kit, headings: [&str; 2], before: &str, after: &str) {
    let language = kit.language;
    // У панели агента может быть свой тёмный фон в светлом окне.
    let colors = if ui.visuals().dark_mode && !kit.colors.is_dark {
        ro_view_kit::Colors::dark()
    } else {
        kit.colors
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let label = TextFormat::simple(font.clone(), colors.weak);
    let pieces = compare_words(before, after);
    let versions = [
        (headings[0], before, PieceKind::Removed, colors.error),
        (headings[1], after, PieceKind::Added, colors.success),
    ];
    for (heading, text, changed, accent) in versions {
        let mut job = LayoutJob::default();
        job.append(&format!("{heading}\n"), 0.0, label.clone());
        let shown = if text.is_empty() {
            let empty = language.pick("Пусто", "Empty");
            job.append(empty, 0.0, TextFormat::simple(font.clone(), colors.weak));
            empty
        } else {
            for piece in &pieces {
                let mut format = TextFormat::simple(font.clone(), colors.text);
                if piece.kind == changed {
                    format.color = accent;
                    format.underline = Stroke::new(1.0, accent);
                } else if piece.kind != PieceKind::Same {
                    continue;
                }
                job.append(&piece.text, 0.0, format);
            }
            text
        };
        let response = ui.add(egui::Label::new(job).wrap());
        response.widget_info(|| {
            WidgetInfo::labeled(
                egui::accesskit::Role::Label,
                true,
                format!("{heading}. {shown}"),
            )
        });
    }
}
