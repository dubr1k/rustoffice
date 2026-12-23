//! Значок окна. На Mac eframe заменяет значок Dock своим, если не передать
//! картинку явно. При сборке сверяем её с тем же размером внутри ICNS.

use egui::IconData;

#[cfg(target_os = "macos")]
const PNG: &[u8] = include_bytes!("../../../packaging/macos/Dock.png");

#[cfg(not(target_os = "macos"))]
const PNG: &[u8] = include_bytes!("../../../packaging/linux/icons/256.png");

/// Значок окна. Испорченный рисунок не мешает запуску: окно получит
/// значок системы по умолчанию.
pub fn window_icon() -> Option<IconData> {
    eframe::icon_data::from_png_bytes(PNG).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn dock_uses_the_bundled_artwork_instead_of_eframe_default() {
        let icon = crate::frame().icon.expect("значок Dock");
        assert_eq!(icon.rgba, window_icon().unwrap().rgba);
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
