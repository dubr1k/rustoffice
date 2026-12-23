//! Клавиатура и ввод с композицией символов, одинаковые для всех редакторов.

use egui::{Event, EventFilter, Id, ImeEvent, Key, Modifiers, Rect, Ui};

/// Тема egui задаёт верхний край даже для одной строки. Выравниваем
/// подсказку, текст и каретку вместе, сохраняя поля и высоту темы.
pub fn singleline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).align(egui::Align2::LEFT_CENTER)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
    Start,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Text(String),
    /// Подтверждение IME образует отдельный шаг отмены, даже внутри слова.
    Commit(String),
    /// Незавершённая композиция. Пустая строка — композиция отменена.
    Preedit(String),
    Enter {
        shift: bool,
    },
    Tab {
        back: bool,
    },
    Backspace {
        word: bool,
    },
    Delete {
        word: bool,
    },
    Move {
        motion: Motion,
        extend: bool,
    },
    Escape,
}

/// Оставляет Tab и стрелки редактору, иначе egui переведёт фокус.
pub fn keep_keys(ui: &Ui, id: Id) {
    let filter = EventFilter {
        tab: true,
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: true,
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
}

/// Сообщает ОС место каретки, чтобы окно выбора символов появилось рядом.
pub fn anchor_ime(ui: &Ui, area: Rect, caret: Rect) {
    ui.ctx().output_mut(|output| {
        output.ime = Some(egui::output::IMEOutput {
            purpose: Default::default(),
            rect: area,
            cursor_rect: caret,
            should_interrupt_composition: false,
        });
    });
}

/// События с прошлого кадра. Сочетания команд к этому времени уже забрало окно.
pub fn read_input(ui: &Ui) -> Vec<Input> {
    let is_mac = ui.ctx().os().is_mac();
    ui.input(|input| {
        let events = input.events.iter();
        events
            .filter_map(|event| translate(event, is_mac))
            .collect()
    })
}

fn translate(event: &Event, is_mac: bool) -> Option<Input> {
    match event {
        Event::Text(text) => {
            let clean: String = text.chars().filter(|symbol| !symbol.is_control()).collect();
            (!clean.is_empty()).then_some(Input::Text(clean))
        }
        Event::Ime(ImeEvent::Preedit { text, .. }) => Some(Input::Preedit(text.clone())),
        Event::Ime(ImeEvent::Commit(text)) if !text.is_empty() => Some(Input::Commit(text.clone())),
        Event::Ime(ImeEvent::Commit(_)) => Some(Input::Preedit(String::new())),
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => key_input(*key, *modifiers, is_mac),
        _ => None,
    }
}

fn key_input(key: Key, modifiers: Modifiers, is_mac: bool) -> Option<Input> {
    // На macOS по словам переходят с Option, на других системах — с Ctrl.
    let word = match is_mac {
        true => modifiers.alt,
        false => modifiers.ctrl,
    };
    let edge = is_mac && modifiers.mac_cmd;
    let motion = match key {
        Key::ArrowLeft if edge => Motion::LineStart,
        Key::ArrowRight if edge => Motion::LineEnd,
        Key::ArrowUp if edge => Motion::Start,
        Key::ArrowDown if edge => Motion::End,
        Key::ArrowLeft if word => Motion::WordLeft,
        Key::ArrowRight if word => Motion::WordRight,
        Key::ArrowLeft => Motion::Left,
        Key::ArrowRight => Motion::Right,
        Key::ArrowUp => Motion::Up,
        Key::ArrowDown => Motion::Down,
        Key::Home if modifiers.ctrl => Motion::Start,
        Key::End if modifiers.ctrl => Motion::End,
        Key::Home => Motion::LineStart,
        Key::End => Motion::LineEnd,
        Key::PageUp => Motion::PageUp,
        Key::PageDown => Motion::PageDown,
        Key::Enter if !modifiers.command && !modifiers.alt => {
            return Some(Input::Enter {
                shift: modifiers.shift,
            });
        }
        Key::Tab if !modifiers.command => {
            return Some(Input::Tab {
                back: modifiers.shift,
            });
        }
        Key::Backspace => return Some(Input::Backspace { word }),
        Key::Delete => return Some(Input::Delete { word }),
        Key::Escape => return Some(Input::Escape),
        _ => return None,
    };
    Some(Input::Move {
        motion,
        extend: modifiers.shift,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_keys_follow_the_system() {
        let moves = |key, modifiers, is_mac| match key_input(key, modifiers, is_mac) {
            Some(Input::Move { motion, .. }) => motion,
            other => panic!("{other:?}"),
        };
        let option = Modifiers::ALT;
        assert_eq!(moves(Key::ArrowLeft, option, true), Motion::WordLeft);
        assert_eq!(
            moves(Key::ArrowLeft, Modifiers::CTRL, false),
            Motion::WordLeft
        );
        assert_eq!(
            moves(Key::ArrowLeft, Modifiers::MAC_CMD, true),
            Motion::LineStart
        );
        assert_eq!(moves(Key::Home, Modifiers::CTRL, false), Motion::Start);
        assert_eq!(key_input(Key::A, Modifiers::NONE, false), None);
    }

    #[test]
    fn control_characters_are_not_typed() {
        let event = Event::Text("\u{8}".to_owned());
        assert_eq!(translate(&event, false), None);
        let commit = Event::Ime(ImeEvent::Commit("日本".to_owned()));
        assert_eq!(
            translate(&commit, false),
            Some(Input::Commit("日本".to_owned()))
        );
    }
}
