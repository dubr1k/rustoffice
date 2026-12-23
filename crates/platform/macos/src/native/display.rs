//! Частота экрана, на котором macOS собирается открыть главное окно.
use objc2::{MainThreadMarker, available};
use objc2_app_kit::NSScreen;

fn supports_fast_refresh(maximum: isize, shortest: f64, longest: f64) -> bool {
    maximum >= 120 && shortest > 0.0 && shortest < longest && longest.is_finite()
}

/// При отсутствии данных оставляем штатную синхронизацию OpenGL.
pub fn variable_refresh() -> bool {
    if available!(macos = 12.0)
        && let Some(main) = MainThreadMarker::new().and_then(NSScreen::mainScreen)
    {
        return supports_fast_refresh(
            main.maximumFramesPerSecond(),
            main.minimumRefreshInterval(),
            main.maximumRefreshInterval(),
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fast_variable_screens_change_the_swap_policy() {
        assert!(supports_fast_refresh(120, 1.0 / 120.0, 1.0 / 24.0));
        assert!(!supports_fast_refresh(60, 1.0 / 60.0, 1.0 / 24.0));
        assert!(!supports_fast_refresh(120, 1.0 / 120.0, 1.0 / 120.0));
        assert!(!supports_fast_refresh(120, 0.0, 0.0));
        assert!(!supports_fast_refresh(120, 0.0, 1.0 / 30.0));
    }
}
