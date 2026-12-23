//! Окна работающего макроса: `MsgBox`, `InputBox` и ожидание.

use egui::{Color32, Context, Id, Key, Modal, Modifiers, RichText, Ui};
use ro_automation::{InputBox, MessageBox};
use ro_i18n::{Language, tr};
use ro_view_kit::Kit;

use super::desk::{Ask, CANCEL, Reply};

/// Что решил пользователь.
pub(super) enum Choice {
    Reply(Reply),
    Stop,
}

const OK: i32 = 1;
type Button = (i32, &'static str, &'static str);
const CANCEL_BUTTON: Button = (CANCEL, "Отмена", "Cancel");

/// Кнопки по младшим битам стиля и номер той, что выбрана сразу.
fn buttons(style: i32) -> (&'static [Button], usize) {
    let all: &[Button] = match style & 7 {
        1 => &[(OK, "ОК", "OK"), CANCEL_BUTTON],
        2 => &[
            (3, "Прервать", "Abort"),
            (4, "Повторить", "Retry"),
            (5, "Пропустить", "Ignore"),
        ],
        3 => &[(6, "Да", "Yes"), (7, "Нет", "No"), CANCEL_BUTTON],
        4 => &[(6, "Да", "Yes"), (7, "Нет", "No")],
        5 => &[(4, "Повторить", "Retry"), CANCEL_BUTTON],
        _ => &[(OK, "ОК", "OK")],
    };
    let chosen = ((style >> 8) & 3) as usize;
    (all, if chosen < all.len() { chosen } else { 0 })
}

/// Что означает Esc. У вопроса «Да — Нет» отказа нет.
fn escaped(style: i32) -> Option<i32> {
    match style & 7 {
        1 | 3 | 5 => Some(CANCEL),
        2 | 4 => None,
        _ => Some(OK),
    }
}

/// Значок сообщения словом: цвет один смысла не передаёт.
fn mark(style: i32, language: Language) -> Option<&'static str> {
    match style & 0x70 {
        16 => Some(language.pick("Ошибка", "Error")),
        32 => Some(language.pick("Вопрос", "Question")),
        48 => Some(language.pick("Внимание", "Warning")),
        64 => Some(language.pick("Сообщение", "Information")),
        _ => None,
    }
}

fn frame(ctx: &Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style()).inner_margin(18.0)
}

/// Кто спрашивает: иначе окно макроса можно принять за окно программы.
fn heading(ui: &mut Ui, language: Language, name: &str, title: Option<&str>) {
    ui.set_max_width(440.0);
    let text = tr!(language, "Макрос {name}", "Macro {name}");
    ui.label(RichText::new(text).weak().small());
    if let Some(title) = title.filter(|own| !own.is_empty()) {
        ui.label(RichText::new(title).size(17.0).strong());
    }
    ui.add_space(6.0);
}

/// Длинный текст прокручивается, чтобы кнопки остались на экране.
fn body(ui: &mut Ui, text: &str) {
    let area = egui::ScrollArea::vertical().max_height(360.0);
    area.show(ui, |ui| ui.add(egui::Label::new(text).wrap()));
}

fn stop_button(ui: &mut Ui, language: Language) -> bool {
    let text = language.pick("Остановить макрос", "Stop the macro");
    ui.add(egui::Button::new(text).frame(false)).clicked()
}

/// Показывает вопрос макроса. `typed` хранит набранное в `InputBox`.
pub(super) fn ask(
    ctx: &Context,
    kit: &Kit,
    name: &str,
    ask: &Ask,
    typed: &mut Option<String>,
) -> Option<Choice> {
    let modal = Modal::new(Id::unique("macro-window")).frame(frame(ctx));
    let shown = modal.show(ctx, |ui| match ask {
        Ask::Message(own) => message(ui, kit, name, own),
        Ask::Input(own) => input(ui, kit, name, own, typed),
        // Остановку показывает окно отладки.
        Ask::Paused(_) => None,
    });
    shown.inner
}

fn message(ui: &mut Ui, kit: &Kit, name: &str, own: &MessageBox) -> Option<Choice> {
    let language = kit.language;
    heading(ui, language, name, own.title.as_deref());
    if let Some(mark) = mark(own.style, language) {
        let color = match own.style & 0x70 {
            16 | 48 => kit.colors.warning,
            _ => ui.visuals().text_color(),
        };
        ui.label(RichText::new(mark).strong().color(color));
    }
    body(ui, &own.text);
    ui.add_space(14.0);
    let (all, chosen) = buttons(own.style);
    let mut answer = None;
    ui.horizontal(|ui| {
        for (index, (number, russian, english)) in all.iter().enumerate() {
            let button = ui.button(language.pick(*russian, *english));
            let is_fresh = ui.memory(|memory| memory.focused().is_none());
            if index == chosen && is_fresh {
                button.request_focus();
            }
            if button.clicked() {
                answer = Some(Choice::Reply(Reply::Button(*number)));
            }
        }
    });
    ui.add_space(6.0);
    if stop_button(ui, language) {
        return Some(Choice::Stop);
    }
    let escape = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if answer.is_none() && escape {
        answer = escaped(own.style).map(|own| Choice::Reply(Reply::Button(own)));
    }
    answer
}

fn input(
    ui: &mut Ui,
    kit: &Kit,
    name: &str,
    own: &InputBox,
    typed: &mut Option<String>,
) -> Option<Choice> {
    let language = kit.language;
    heading(ui, language, name, own.title.as_deref());
    body(ui, &own.text);
    ui.add_space(8.0);
    let is_new = typed.is_none();
    let text = typed.get_or_insert_with(|| own.value.clone());
    let field = ui.add(ro_view_kit::singleline(text).desired_width(400.0));
    if is_new {
        field.request_focus();
    }
    let mut is_done = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let mut is_refused = false;
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        is_done |= ui.button(language.pick("ОК", "OK")).clicked();
        is_refused |= ui.button(language.pick("Отмена", "Cancel")).clicked();
    });
    ui.add_space(6.0);
    if stop_button(ui, language) {
        return Some(Choice::Stop);
    }
    is_refused |= ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    match (is_done, is_refused) {
        (true, _) => Some(Choice::Reply(Reply::Text(Some(text.clone())))),
        (_, true) => Some(Choice::Reply(Reply::Text(None))),
        _ => None,
    }
}

/// Окно ожидания. Пока макрос работает, документ не меняют. Первые мгновения
/// окно невидимо: короткие макросы закончатся раньше. `true` — остановить.
pub(super) fn wait(
    ctx: &Context,
    language: Language,
    name: &str,
    is_visible: bool,
    is_stopping: bool,
) -> bool {
    let modal = Modal::new(Id::unique("macro-wait"));
    if !is_visible {
        let modal = modal.frame(egui::Frame::NONE);
        modal
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| ui.allocate_space(egui::Vec2::ZERO));
        return false;
    }
    let shown = modal.frame(frame(ctx)).show(ctx, |ui| {
        let title = language.pick("Макрос выполняется", "The macro is running");
        heading(ui, language, name, Some(title));
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(match is_stopping {
                true => language.pick("Останавливается…", "Stopping…"),
                false => language.pick(
                    "Документ изменится, когда макрос закончит.",
                    "The document will change when the macro finishes.",
                ),
            });
        });
        ui.add_space(14.0);
        let button = egui::Button::new(language.pick("Остановить", "Stop"));
        let button = ui.add_enabled(!is_stopping, button);
        if ui.memory(|memory| memory.focused().is_none()) {
            button.request_focus();
        }
        // Escape прерывает макрос, как в Office.
        let is_escaped = ui.input(|input| input.key_pressed(Key::Escape));
        button.clicked() || is_escaped && !is_stopping
    });
    shown.inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_chooses_buttons_and_escape() {
        let numbers = |style| {
            let (all, chosen) = buttons(style);
            (all.iter().map(|own| own.0).collect::<Vec<_>>(), chosen)
        };
        assert_eq!(numbers(0), (vec![1], 0));
        assert_eq!(numbers(3 + 32 + 256), (vec![6, 7, 2], 1));
        assert_eq!(numbers(4 + 768), (vec![6, 7], 0));
        assert_eq!(escaped(4), None);
        assert_eq!(escaped(3), Some(2));
        assert_eq!(escaped(48), Some(1));
    }
}
