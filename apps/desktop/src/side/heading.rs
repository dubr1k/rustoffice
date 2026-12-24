//! Заголовок левой панели и выбор размера её текста.

use crate::{request::Request, settings::Settings};
use egui::{Align, Align2, Label, Layout, RichText, TextStyle, Ui, vec2};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::Language;
use ro_view_kit::{Icon, icon_button, paint_icon, toggle_button};

use crate::settings::{DEFAULT_OUTLINE_SIZE, OUTLINE_SIZES};

impl super::Side {
    /// Стиль действует внутри левой панели. Документ рисуется в соседнем Ui.
    pub fn heading(
        &mut self,
        ui: &mut Ui,
        language: Language,
        document: &OpenDocument,
        settings: &mut Settings,
        output: &mut Vec<Request>,
    ) {
        let kind = document.kind();
        let mut thumbs = settings
            .thumbnails
            .get(kind.id())
            .copied()
            .unwrap_or(matches!(kind, DocumentKind::Pdf | DocumentKind::Slides));
        let title = match document {
            OpenDocument::Writer(_) if thumbs => ("Страницы", "Pages"),
            OpenDocument::Markdown(own)
                if ui.available_width() < 252.
                    && matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)) =>
            {
                ("Структура", "Outline")
            }
            OpenDocument::Markdown(own)
                if matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)) =>
            {
                ("Структура файла", "File outline")
            }
            OpenDocument::Writer(_) | OpenDocument::Markdown(_) | OpenDocument::Latex(_) => {
                ("Оглавление", "Contents")
            }
            OpenDocument::Sheets(_) if ui.available_width() < 252. => ("Листы", "Sheets"),
            OpenDocument::Sheets(_) => ("Листы и имена", "Sheets and names"),
            OpenDocument::Slides(_) => ("Слайды", "Slides"),
            OpenDocument::Pdf(_) => ("Навигация", "Navigation"),
        };
        let title = language.pick(title.0, title.1);
        let compact = ui.available_width() < 196.;
        let extent = vec2(ui.available_width(), 28.);
        let close = language.pick("Скрыть левую панель", "Hide sidebar");
        let mut controls = |ui: &mut Ui| {
            if icon_button(ui, Icon::Close, close, true).clicked() {
                output.push(ro_shell::Command::Toggle(ro_shell::Panel::Outline).into());
            }
            let choices = [
                (true, Icon::Sorter, language.pick("Миниатюры", "Thumbnails")),
                (
                    false,
                    Icon::Bullets,
                    language.pick("Кратко", "Compact list"),
                ),
            ];
            for (value, icon, name) in choices {
                if toggle_button(ui, icon, name, thumbs == value).clicked() {
                    // Из закладок и структуры проекта переключатель ведёт к содержимому.
                    self.has_bookmarks = false;
                    if kind == DocumentKind::Latex {
                        self.is_single = true;
                    }
                    thumbs = value;
                    settings.thumbnails.insert(kind.id().into(), value);
                }
            }
        };
        ui.allocate_ui_with_layout(extent, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            ui.spacing_mut().button_padding.x = 4.;
            if !compact {
                controls(ui);
            }
            menu(
                ui,
                language,
                &mut settings.outline_size,
                &mut self.width_step,
            );
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(title).strong()).wrap());
            });
        });
        if compact {
            ui.allocate_ui_with_layout(extent, Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                controls(ui);
            });
        }
        let font = ro_view_kit::control_font(ui, f32::from(settings.outline_size));
        ui.style_mut().text_styles.insert(TextStyle::Body, font);
        if thumbs != self.thumbnails {
            self.current = None;
            self.scroll = None;
        }
        self.thumbnails = thumbs;
    }
}

fn menu(ui: &mut Ui, language: Language, size: &mut u8, width_step: &mut Option<i16>) {
    let name = language.pick("Размер текста левой панели", "Sidebar text size");
    let width = language.pick("Ширина панели", "Sidebar width");
    let unit = language.pick("пт", "pt");
    let default = language.pick("по умолчанию", "default");
    let button = RichText::new("Aa").size(16.0);
    let trigger = ui
        .add(
            egui::Button::new(button)
                .frame_when_inactive(false)
                .min_size(vec2(28., 28.)),
        )
        .accessible_name(format!("{name}, {size} {unit}"))
        .on_hover_text(format!("{name} · {size} {unit}\n{width}"));
    egui::Popup::menu(&trigger).show(|ui| {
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
        ui.separator();
        ui.strong(width);
        ui.horizontal(|ui| {
            for (step, text) in [
                (-48, language.pick("Уже", "Narrower")),
                (0, language.pick("Обычная", "Default")),
                (48, language.pick("Шире", "Wider")),
            ] {
                if ui.button(text).clicked() {
                    *width_step = Some(step);
                    ui.ctx().request_repaint();
                    ui.close();
                }
            }
        });
    });
}
