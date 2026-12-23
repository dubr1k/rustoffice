//! Сочетания клавиш из общего каталога.

use egui::{Context, Event, ImeEvent, Key, Modifiers};
use ro_shell::{Action, Command, Keys, catalog};

fn matches(keys: &Keys, key: Key, pressed: Modifiers) -> bool {
    let wanted = match keys.key {
        "=" => key == Key::Equals || key == Key::Plus,
        name => Key::from_name(name) == Some(key),
    };
    // Плюс на многих раскладках набирают с Shift.
    let shift = pressed.shift == keys.shift || key == Key::Plus;
    let tab_control =
        cfg!(target_os = "macos") && key == Key::Tab && pressed.ctrl && !pressed.mac_cmd;
    wanted && shift && pressed.alt == keys.alt && (pressed.command || tab_control) == keys.primary
}

/// Команды, которые внутри поля ввода выполняет само поле.
pub(crate) fn belongs_to_field(command: &Command) -> bool {
    matches!(
        command,
        Command::Edit(_) | Command::Copy | Command::Cut | Command::Paste | Command::PastePlain
    ) && *command != Command::Edit(Action::Recalculate)
}

/// Команда, сочетание которой нажали.
fn pressed(event: &Event) -> Option<&'static Command> {
    let Event::Key {
        key,
        pressed: true,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    let mut all = catalog().iter();
    let found = all.find(|entry| {
        let keys = entry.keys.as_ref();
        keys.is_some_and(|keys| matches(keys, *key, *modifiers))
    });
    found.map(|entry| &entry.command)
}

/// Ввод с клавиатуры: набор, правка и буфер обмена.
pub(crate) fn is_typing(event: &Event) -> bool {
    matches!(event, Event::Key { .. } | Event::Copy | Event::Cut) || is_text(event)
}

/// Новый текст. Некоторые системы присылают обычный набор событиями IME.
pub(crate) fn is_text(event: &Event) -> bool {
    match event {
        Event::Text(_)
        | Event::Paste(_)
        | Event::PasteImage(_)
        | Event::Ime(ImeEvent::Commit(_)) => true,
        Event::Ime(ImeEvent::Preedit { text, .. }) => !text.is_empty(),
        _ => false,
    }
}

/// Сочетания команд одного кадра.
#[derive(Default)]
pub struct Taken {
    pub commands: Vec<Command>,
    /// Команда, перед которой в этом кадре что-то набрали: сначала это войдёт
    /// в документ.
    pub held: Option<Command>,
    /// Клавиши, нажатые после неё.
    pub later: Vec<Event>,
}

/// Забирает из кадра сочетания команд. Остальные события остаются документу.
/// `needs_text` — команде нужен документ вместе с набранным.
pub fn take(ctx: &Context, needs_text: impl Fn(&Command) -> bool) -> Taken {
    let is_field = ctx.text_edit_focused();
    let mut taken = Taken::default();
    let mut has_typed = false;
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            if taken.held.is_some() {
                if is_typing(event) {
                    taken.later.push(event.clone());
                }
                return !is_typing(event);
            }
            match pressed(event) {
                Some(command) if !(is_field && belongs_to_field(command)) => {
                    match (has_typed || is_field) && needs_text(command) {
                        true => taken.held = Some(command.clone()),
                        false => taken.commands.push(command.clone()),
                    }
                    false
                }
                _ => {
                    let is_release = matches!(event, Event::Key { pressed: false, .. });
                    has_typed |= is_typing(event) && !is_release;
                    true
                }
            }
        });
    });
    taken
}

/// Событие буфера обмена, адресованное документу.
pub enum Clipboard {
    Copy,
    Cut,
    Paste(String),
    /// В буфере только изображение.
    Image(std::sync::Arc<egui::ColorImage>),
}

/// Забирает события буфера обмена, если их не ждёт поле ввода.
pub fn take_clipboard(ctx: &Context) -> Vec<Clipboard> {
    if ctx.text_edit_focused() {
        return Vec::new();
    }
    let mut output = Vec::new();
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            output.push(match event {
                Event::Copy => Clipboard::Copy,
                Event::Cut => Clipboard::Cut,
                Event::Paste(text) => Clipboard::Paste(text.clone()),
                Event::PasteImage(image) => Clipboard::Image(image.clone()),
                _ => return true,
            });
            false
        });
    });
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_names_a_real_key() {
        for entry in catalog() {
            let Some(keys) = entry.keys else { continue };
            let name = if keys.key == "=" { "Equals" } else { keys.key };
            assert!(Key::from_name(name).is_some(), "{:?}", entry.command);
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn control_tab_reaches_the_tab_bar() {
        let next = ro_shell::shortcut(&Command::NextTab).unwrap();
        let previous = ro_shell::shortcut(&Command::PreviousTab).unwrap();
        assert!(matches(&next, Key::Tab, Modifiers::CTRL));
        assert!(matches(
            &previous,
            Key::Tab,
            Modifiers::CTRL | Modifiers::SHIFT
        ));
        assert!(!matches(&next, Key::Tab, Modifiers::NONE));
        assert!(!matches(&next, Key::Tab, Modifiers::CTRL | Modifiers::ALT));
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let save = ro_shell::shortcut(&Command::Save).unwrap();
        let copy = ro_shell::shortcut(&Command::SaveAs).unwrap();
        let command = Modifiers::COMMAND;
        assert!(matches(&save, Key::S, command));
        assert!(!matches(&save, Key::S, command | Modifiers::SHIFT));
        assert!(matches(&copy, Key::S, command | Modifiers::SHIFT));
        assert!(!matches(&save, Key::S, Modifiers::NONE));
        let zoom = ro_shell::shortcut(&Command::ZoomIn).unwrap();
        assert!(matches(&zoom, Key::Plus, command | Modifiers::SHIFT));
    }
}
