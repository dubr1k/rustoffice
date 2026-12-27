//! В пакете macOS значок Dock выбирает система. Для запуска без пакета
//! оставляем копию одного из размеров RustOffice.icns.

use egui::IconData;

#[cfg(target_os = "macos")]
const PNG: &[u8] = include_bytes!("../../../packaging/macos/Dock.png");

#[cfg(not(target_os = "macos"))]
const PNG: &[u8] = include_bytes!("../../../packaging/linux/icons/256.png");

/// Значок окна. Ошибка чтения PNG не мешает запуску.
pub fn window_icon() -> Option<IconData> {
    #[cfg(target_os = "macos")]
    if let Ok(exe) = std::env::current_exe() {
        return macos_icon(&exe);
    }
    eframe::icon_data::from_png_bytes(PNG).ok()
}

#[cfg(target_os = "macos")]
fn macos_icon(exe: &std::path::Path) -> Option<IconData> {
    if let Some(dir) = exe.parent()
        && dir.ends_with("Contents/MacOS")
        && dir.ancestors().nth(2).and_then(|p| p.extension()) == Some("app".as_ref())
    {
        // В eframe отсутствие значка включает логотип egui. Явно пустой
        // значок оставляет системный ICNS без подмены при первом кадре.
        return Some(IconData::default());
    }
    eframe::icon_data::from_png_bytes(PNG).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn dock_keeps_the_system_icon_only_in_an_app_bundle() {
        use std::path::Path;

        let bundled = Path::new("/Applications/RustOffice.app/Contents/MacOS/rustoffice-desktop");
        assert_eq!(macos_icon(bundled), Some(IconData::default()));
        let loose = Path::new("target/release/rustoffice-desktop");
        let icon = macos_icon(loose).expect("значок при запуске без пакета");
        assert_eq!(crate::frame().icon.as_deref(), Some(&icon));
        assert_eq!(icon.rgba[3], 0);
    }

    #[test]
    fn icon_is_a_square_picture() {
        let icon = window_icon().expect("значок разбирается");
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        // Углы прозрачные, середина видна: это не пустой рисунок.
        let alpha = |x: usize, y: usize| icon.rgba[(y * 256 + x) * 4 + 3];
        assert!(alpha(128, 128) > 0);
    }
}
