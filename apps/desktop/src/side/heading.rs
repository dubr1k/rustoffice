//! Заголовок левой панели и выбор размера её текста.

use egui::{Align, Align2, FontId, Label, Layout, RichText, TextStyle, Ui, vec2};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_view_kit::{Icon, paint_icon};

use crate::settings::{DEFAULT_OUTLINE_SIZE, OUTLINE_SIZES};

/// Стиль действует внутри левой панели. Документ рисуется в соседнем Ui.
pub fn heading(ui: &mut Ui, language: Language, document: &OpenDocument, size: &mut u8) {
    let title = match document {
        OpenDocument::Markdown(own)
            if matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)) =>
        {
            ("Структура файла", "File outline")
        }
        OpenDocument::Writer(_) | OpenDocument::Markdown(_) | OpenDocument::Latex(_) => {
            ("Оглавление", "Contents")
        }
        OpenDocument::Sheets(_) => ("Листы и имена", "Sheets and names"),
        OpenDocument::Slides(_) => ("Слайды", "Slides"),
        OpenDocument::Pdf(_) => ("Навигация", "Navigation"),
    };
    let title = language.pick(title.0, title.1);
    ui.add_space(4.0);
    let extent = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(extent, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        menu(ui, language, size);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(Label::new(RichText::new(title).strong()).wrap());
        });
    });
    ui.add_space(2.0);
    let font = FontId::proportional(f32::from(*size));
    ui.style_mut().text_styles.insert(TextStyle::Body, font);
}

fn menu(ui: &mut Ui, language: Language, size: &mut u8) {
    let name = language.pick("Размер текста левой панели", "Sidebar text size");
    let unit = language.pick("пт", "pt");
    let default = language.pick("по умолчанию", "default");
    let button = RichText::new("Aa").size(16.0);
    ui.menu_button(button, |ui| {
        ui.set_min_width(196.0);
        ui.spacing_mut().button_padding = vec2(8.0, 2.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.strong(name);
        ui.separator();
        for points in OUTLINE_SIZES {
            let mut label = format!("{points} {unit}");
            if points == DEFAULT_OUTLINE_SIZE {
                label.push_str(&format!(" · {default}"));
            }
            let color = ui.visuals().text_color();
            let sample = RichText::new(label).size(f32::from(points)).color(color);
            let option = ui.selectable_value(size, points, sample);
            if *size == points {
                let area = option.rect.shrink2(vec2(8.0, 0.0));
                let check = Align2::RIGHT_CENTER.align_size_within_rect(vec2(16.0, 16.0), area);
                paint_icon(ui.painter(), check, Icon::Check, color);
            }
            if option.clicked() {
                ui.close();
            }
        }
    })
    .response
    .accessible_name(format!("{name}, {size} {unit}"))
    .on_hover_text(format!("{name} · {size} {unit}"));
}
