//! Системный акцент AppKit. Читаем по запросу, без таймера перерисовки.
use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSColorSpace};
use std::cell::Cell;
use std::time::{Duration, Instant};

pub fn accent_color() -> Option<[u8; 3]> {
    MainThreadMarker::new()?;
    thread_local! {
        static CACHE: Cell<Option<(Instant,[u8;3])>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| {
        if let Some((at, rgb)) = cache.get()
            && at.elapsed() < Duration::from_millis(400)
        {
            return Some(rgb);
        }
        let color =
            NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        let rgb = [
            color.redComponent(),
            color.greenComponent(),
            color.blueComponent(),
        ]
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        cache.set(Some((Instant::now(), rgb)));
        Some(rgb)
    })
}
