//! Клавиши формы: события `KeyDown`, кнопка по Enter и отказ по Esc.

use std::collections::HashMap;

use egui::{Id, Key, Ui};
use ro_automation::{Act, Pane};
use ro_macros::ControlKind;

/// Клавиши, которые не вводят текст, и их номера в Windows.
const KEYS: [(Key, i32); 25] = [
    (Key::Backspace, 8),
    (Key::Tab, 9),
    (Key::Enter, 13),
    (Key::Escape, 27),
    (Key::PageUp, 33),
    (Key::PageDown, 34),
    (Key::End, 35),
    (Key::Home, 36),
    (Key::ArrowLeft, 37),
    (Key::ArrowUp, 38),
    (Key::ArrowRight, 39),
    (Key::ArrowDown, 40),
    (Key::Delete, 46),
    (Key::F1, 112),
    (Key::F2, 113),
    (Key::F3, 114),
    (Key::F4, 115),
    (Key::F5, 116),
    (Key::F6, 117),
    (Key::F7, 118),
    (Key::F8, 119),
    (Key::F9, 120),
    (Key::F10, 121),
    (Key::F11, 122),
    (Key::F12, 123),
];

pub(super) fn take(ui: &Ui, pane: &Pane, ids: &HashMap<usize, Id>, acts: &mut Vec<Act>) {
    let focused = ui.memory(|memory| memory.focused());
    let at = ids.iter().find(|(_, id)| focused == Some(**id));
    let at = at.map(|(at, _)| *at);
    let (pressed, shift) = ui.input(|input| {
        let pressed: Vec<(Key, i32)> = KEYS
            .into_iter()
            .filter(|(key, _)| input.key_pressed(*key))
            .collect();
        let keys = input.modifiers;
        let shift = i32::from(keys.shift) + 2 * i32::from(keys.ctrl) + 4 * i32::from(keys.alt);
        (pressed, shift)
    });
    for (key, code) in pressed {
        if let Some(at) = at {
            acts.push(Act::Key(at, code, shift));
        }
        let control = at.map(|at| &pane.items[at].control);
        let takes_enter = control.is_some_and(|own| {
            own.kind == ControlKind::CommandButton
                || own.kind == ControlKind::TextBox && own.is_multiline
        });
        let is_wanted = |own: &ro_macros::Control| match key {
            Key::Enter => own.is_default && !takes_enter,
            Key::Escape => own.is_cancel,
            _ => false,
        };
        let mut all = pane.items.iter().enumerate();
        let button = all.find(|(at, own)| {
            own.control.kind == ControlKind::CommandButton
                && is_wanted(&own.control)
                && pane.is_live(*at)
        });
        if let Some((button, _)) = button {
            acts.push(Act::Press(Some(button)));
        }
    }
}
