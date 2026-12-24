//! На трекпаде режим масштабирования выбирается в начале касания.

use egui::{Context, Event, MouseWheelSource, Plugin, RawInput, TouchPhase};

pub(crate) struct Trackpad;

impl Plugin for Trackpad {
    fn debug_name(&self) -> &'static str {
        "RustOffice Trackpad"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        for event in &mut input.events {
            let Event::MouseWheel {
                source,
                phase,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            // egui запоминает ⌘ при Start и добавляет новые модификаторы при Move.
            // Инерция имеет свой Start, когда пальцы уже сняты. В обоих случаях
            // поздняя ⌘ относится к клавишам, например ⌘S, а не к прокрутке.
            if *source == MouseWheelSource::Momentum
                || (*source == MouseWheelSource::Trackpad && *phase == TouchPhase::Move)
            {
                modifiers.command = false;
                modifiers.mac_cmd = false;
            }
        }
    }
}
