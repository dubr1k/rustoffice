//! Окно целиком помещается на экран при первом показе.
//!
//! При масштабе 150 % на экране 1920 × 1080 помещается только 1280 × 720
//! точек, а окно открывается размером 1280 × 820. Windows ставит его со
//! сдвигом, и кнопка закрытия уходит за край. Такое окно разворачивается.

use egui::{Context, Vec2, ViewportCommand};

/// Высота панели задач или панели рабочего стола в точках.
const TASKBAR: f32 = 48.0;

/// Проверяет размер, когда система сообщила о мониторе. Возвращает `true`,
/// если проверка закончена и повторять её не нужно.
pub(crate) fn check(ctx: &Context) -> bool {
    let (monitor, outer) = ctx.input(|input| {
        let viewport = input.viewport();
        (viewport.monitor_size, viewport.outer_rect)
    });
    let (Some(monitor), Some(outer)) = (monitor, outer) else {
        return false;
    };
    if is_larger(outer.size(), monitor) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
    }
    true
}

fn is_larger(window: Vec2, monitor: Vec2) -> bool {
    // Неизвестный размер монитора некоторые системы сообщают нулём.
    monitor.min_elem() > 0.0 && (window.x > monitor.x || window.y > monitor.y - TASKBAR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn window_is_compared_with_the_work_area() {
        let window = vec2(1296.0, 859.0);
        // 1920 × 1080 при 100, 125 и 150 %.
        assert!(!is_larger(window, vec2(1920.0, 1080.0)));
        assert!(is_larger(window, vec2(1536.0, 864.0)));
        assert!(is_larger(window, vec2(1280.0, 720.0)));
        assert!(!is_larger(window, vec2(0.0, 0.0)));
    }
}
