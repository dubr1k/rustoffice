//! Короткие команды в строках инспектора и формах.

use egui::Button;

/// Оставляем высоту и отступы темы даже для однострочной подписи.
/// У Button::small рамка по высоте совпадает со строкой текста.
pub(crate) fn pill(label: &str) -> Button<'_> {
    Button::new(label).corner_radius(12)
}
