//! Переход на страницу PDF по номеру из строки состояния.

use egui::{Button, Key, Popup, PopupCloseBehavior, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::PdfSession;

use crate::request::Request;

pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    session: &PdfSession,
    summary: &str,
    small: bool,
    output: &mut Vec<Request>,
) {
    let count = session.model().pages.len();
    let name = language.pick("Перейти на страницу", "Go to page");
    let button = Button::new(summary).truncate();
    let button = if small {
        ui.add_sized([115., 26.], button)
    } else {
        ui.add(button)
    };
    let button = button.on_hover_text(format!("{name} · {summary}"));
    let id = button.id.with(session.id());
    Popup::menu(&button)
        .id(id)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(180.);
            ui.strong(name);
            let mut value = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
            if button.clicked() {
                value.clear();
            }
            let title = language.pick("Номер страницы", "Page number");
            let input = ro_view_kit::singleline(&mut value)
                .id_salt(("pdf page number", session.id()))
                .hint_text(tr!(language, "От 1 до {count}", "1 to {count}"))
                .desired_width(160.)
                .char_limit(20);
            let field = ui.add(input).accessible_name(title);
            if button.clicked() {
                field.request_focus();
            }
            let page = value
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=count).contains(n));
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if page.is_none() && !value.is_empty() {
                ui.label(tr!(
                    language,
                    "Введите число от 1 до {count}",
                    "Enter a number from 1 to {count}"
                ));
                if enter {
                    field.request_focus();
                }
            }
            let go = Button::new(language.pick("Перейти", "Go"));
            let take = ui.add_enabled(page.is_some(), go).clicked() || enter;
            if take && let Some(number) = page {
                output.push(Request::ShowPages(number - 1..number));
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(id, value));
        });
}
