//! Свойства слайда: макет, фон, тема и участие в показе.

use egui::{ComboBox, Sense, Ui, vec2};
use ro_i18n::Language;
use ro_shell::Action;
use ro_shell::actions::SlideAction;
use ro_slides::shapes::{Backdrop, Fill, Theme};
use ro_slides::{LayoutId, PageKind, Presentation, Slide, SlideId, themes};
use ro_view_kit::rgb;

use super::ask;
use crate::inspector::look::{color, label};
use crate::inspector::{grid, row};
use crate::request::Request;

pub fn show(
    ui: &mut Ui,
    language: Language,
    deck: &Presentation,
    slide: &Slide,
    theme: &Theme,
    output: &mut Vec<Request>,
) {
    grid(ui, "slide", |ui| {
        match slide.id.kind() {
            PageKind::Slide => layouts(ui, language, deck, slide, output),
            PageKind::Layout(_) => {
                label(ui, language.pick("Название", "Name"));
                layout_name(ui, language, slide.id, deck.layout_name(slide), output);
                ui.end_row();
            }
            PageKind::Master(_) => {}
        }
        let title = language.pick("Фон", "Background");
        label(ui, title);
        let shown = deck.background(slide);
        let current = shown.map_or([255; 3], |known| known.tone(theme));
        let none = match slide.id.kind() {
            PageKind::Slide => language.pick("Как в макете", "Same as layout"),
            PageKind::Layout(_) => language.pick("Как в образце", "Same as master"),
            PageKind::Master(_) => language.pick("Без фона", "No background"),
        };
        if let Some(picked) = color(ui, language, theme, Some(current), (title, none)) {
            let background = picked.map(|color| Backdrop {
                fill: Fill::Solid(color),
            });
            ask(output, SlideAction::Background(background));
        }
        ui.end_row();
        label(ui, language.pick("Тема", "Theme"));
        theme_list(ui, language, theme, output);
        ui.end_row();
        let count = slide.shapes.len().to_string();
        row(ui, language.pick("Фигур", "Shapes"), &count);
        let steps = slide.animation_steps();
        if steps > 0 {
            let name = language.pick("Шагов анимации", "Animation steps");
            row(ui, name, &steps.to_string());
        }
    });
    let button = ui.button(language.pick("Оформление слайдов…", "Slide design…"));
    super::gallery::show(ui, &button, language, theme, output);
    if slide.id.is_page() {
        return;
    }
    let mut hidden = slide.hidden;
    let name = language.pick("Пропускать при показе", "Skip in the slideshow");
    if ui.checkbox(&mut hidden, name).changed() {
        output.push(Action::ToggleHidden.into());
    }
}

/// Макет, на котором стоит слайд.
fn layouts(
    ui: &mut Ui,
    language: Language,
    deck: &Presentation,
    slide: &Slide,
    output: &mut Vec<Request>,
) {
    label(ui, language.pick("Макет", "Layout"));
    ComboBox::from_id_salt("layout")
        .width(130.0)
        .truncate()
        .height(320.0)
        .selected_text(deck.layout_name(slide))
        .show_ui(ui, |ui| {
            for (at, layout) in deck.layouts.iter().enumerate() {
                let id = LayoutId(at as u32);
                let is_on = id == slide.layout;
                if ui.selectable_label(is_on, &layout.name).clicked() {
                    ask(output, SlideAction::Layout(id));
                }
            }
        })
        .response
        .accessible_name(language.pick("Макет слайда", "Slide layout"));
    ui.end_row();
}

/// Название макета. Пустое не принимается.
fn layout_name(
    ui: &mut Ui,
    language: Language,
    page: SlideId,
    name: &str,
    output: &mut Vec<Request>,
) {
    let id = ui.scope_id().with(("layout name", page.0));
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| name.to_owned());
    let title = language.pick("Название макета", "Layout name");
    let field = ro_view_kit::singleline(&mut text)
        .id(id.with("field"))
        .desired_width(130.0);
    let field = ui.add(field);
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, "");
        info.label = Some(title.to_owned());
        info
    });
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    if field.lost_focus() && !text.trim().is_empty() && text != name {
        let action = SlideAction::RenameLayout(page, text);
        output.push(Request::Commit(action.into()));
    }
}

/// Готовые темы меняют цвета и шрифты всех слайдов этого образца.
fn theme_list(ui: &mut Ui, language: Language, theme: &Theme, output: &mut Vec<Request>) {
    let all = themes();
    let is_same = |own: &Theme| {
        own.colors == theme.colors && own.major == theme.major && own.minor == theme.minor
    };
    let current = all.iter().find(|(_, _, own)| is_same(own));
    let name = match current {
        Some((_, name, _)) => name.get(language),
        None if theme.name.is_empty() => language.pick("Своя", "Custom"),
        None => &theme.name,
    };
    ComboBox::from_id_salt("theme")
        .width(130.0)
        .truncate()
        .height(320.0)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (_, name, own) in &all {
                ui.horizontal(|ui| {
                    // Полоса цветов: фон, текст и акценты.
                    let size = vec2(64.0, 14.0);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let wide = rect.width() / 8.0;
                    let order = [1, 0, 4, 5, 6, 7, 8, 9];
                    for (at, index) in order.into_iter().enumerate() {
                        let corner = rect.min + vec2(wide * at as f32, 0.0);
                        let part = egui::Rect::from_min_size(corner, vec2(wide, rect.height()));
                        ui.painter().rect_filled(part, 0.0, rgb(own.colors[index]));
                    }
                    let name = name.get(language);
                    if ui.selectable_label(is_same(own), name).clicked() {
                        ask(output, SlideAction::Theme(Box::new(own.clone())));
                        ui.close();
                    }
                });
            }
        })
        .response
        .accessible_name(language.pick("Тема слайдов", "Slide theme"));
}
