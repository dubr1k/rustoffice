//! На трекпаде режим масштабирования выбирается в начале касания.

use egui::{Context, Event, MouseWheelSource, Plugin, RawInput, TouchPhase};

#[derive(Default)]
pub(crate) struct Trackpad {
    after_pinch: bool,
}

impl Plugin for Trackpad {
    fn debug_name(&self) -> &'static str {
        "RustOffice Trackpad"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        // Инерция предыдущей прокрутки иногда приходит вместе со щипком
        // или после него. Новое касание снова разрешает обычную прокрутку.
        let pinching = input
            .events
            .iter()
            .any(|e| matches!(e, Event::Zoom(f) if *f != 1.));
        if pinching {
            self.after_pinch = true;
        } else if input.events.iter().any(|e| {
            matches!(
                e,
                Event::MouseWheel {
                    source: MouseWheelSource::Trackpad,
                    phase: TouchPhase::Start | TouchPhase::Move,
                    ..
                }
            )
        }) {
            self.after_pinch = false;
        }
        for event in &mut input.events {
            let Event::MouseWheel {
                source,
                phase,
                modifiers,
                delta,
                ..
            } = event
            else {
                continue;
            };
            // При переходе от прокрутки к щипку macOS может передать
            // последнее смещение обеих осей в том же кадре, что и Zoom.
            if (pinching && *source == MouseWheelSource::Trackpad)
                || (self.after_pinch && *source == MouseWheelSource::Momentum)
            {
                *delta = egui::Vec2::ZERO;
            }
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
