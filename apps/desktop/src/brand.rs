//! Встроенные логотипы RustOffice и агентов. Каждую версию распаковываем один раз на контекст окна.
use egui::{ColorImage, Id, Image, TextureHandle, TextureOptions, Ui};

fn artwork(full: bool, dark: bool) -> &'static [u8] {
    match (full, dark) {
        (true, false) => include_bytes!("../assets/ink/logo.png"),
        (true, true) => include_bytes!("../assets/ink/logo-dark.png"),
        (false, false) => include_bytes!("../assets/ink/mark.png"),
        (false, true) => include_bytes!("../assets/ink/mark-dark.png"),
    }
}

pub(crate) fn texture(ui: &Ui, key: Id, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    if let Some(texture) = ui.data(|data| data.get_temp::<TextureHandle>(key)) {
        return Some(texture);
    }
    let png = eframe::icon_data::from_png_bytes(bytes).ok()?;
    let pixels =
        ColorImage::from_rgba_unmultiplied([png.width as usize, png.height as usize], &png.rgba);
    let texture = ui.ctx().load_texture(name, pixels, TextureOptions::LINEAR);
    ui.data_mut(|data| data.insert_temp(key, texture.clone()));
    Some(texture)
}

pub fn show(ui: &mut Ui, full: bool, dark: bool) {
    let key = Id::unique(("rustoffice-ink", full, dark));
    let Some(texture) = texture(ui, key, "RustOffice Ink", artwork(full, dark)) else {
        if full {
            ui.heading("RustOffice");
        }
        return;
    };
    let width = if full {
        ui.available_width().min(480.0)
    } else {
        26.0
    };
    let resolution = texture.resolution_vec2();
    let size = resolution * (width / resolution.x);
    ui.add(Image::new((texture.id(), size)).alt_text("RustOffice"));
}

#[test]
fn ink_has_both_themes_at_matching_sizes() {
    for full in [true, false] {
        let light = eframe::icon_data::from_png_bytes(artwork(full, false)).unwrap();
        let dark = eframe::icon_data::from_png_bytes(artwork(full, true)).unwrap();
        assert_eq!((light.width, light.height), (dark.width, dark.height));
        assert_eq!(light.width > light.height, full);
        assert!(light.rgba != dark.rgba);
    }
}
