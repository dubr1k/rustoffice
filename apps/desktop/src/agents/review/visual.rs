//! Снимки одного слайда для проверки предложения человеком.

use egui::{ColorImage, Id, Image, TextureHandle, TextureOptions, Ui};
use ro_i18n::{Language, tr};
use ro_storage::Fingerprint;

// В контексте окна держим только одну пару снимков, а не все предложения.
#[derive(Clone)]
struct Cached {
    mark: Fingerprint,
    before: Option<TextureHandle>,
    after: Option<TextureHandle>,
    failed: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    mark: Fingerprint,
    before: Option<(usize, &[u8])>,
    after: Option<(usize, &[u8])>,
) {
    let key = Id::unique("agent slide review textures");
    let cached = ui.data(|data| data.get_temp::<Cached>(key));
    let cached = match cached.filter(|own| own.mark == mark) {
        Some(own) => own,
        None => {
            let load = |name, bytes: Option<(usize, &[u8])>| {
                bytes.map(|(_, bytes)| texture(ui, name, bytes)).transpose()
            };
            let own = match (
                load("Agent slide before", before),
                load("Agent slide proposed", after),
            ) {
                (Ok(before), Ok(after)) => Cached {
                    mark,
                    before,
                    after,
                    failed: false,
                },
                _ => Cached {
                    mark,
                    before: None,
                    after: None,
                    failed: true,
                },
            };
            ui.data_mut(|data| data.insert_temp(key, own.clone()));
            own
        }
    };
    if cached.failed {
        return unavailable(ui, language);
    }
    ui.separator();
    ui.strong(language.pick(
        "Предпросмотр одного затронутого слайда",
        "Preview of one affected slide",
    ));
    ui.weak(language.pick(
        "Внешний вид может отличаться при открытии в других программах.",
        "Appearance may differ in other applications.",
    ));
    let draw = |ui: &mut Ui, before_side: bool| {
        let (heading, page, texture) = if before_side {
            (
                language.pick("Было", "Before"),
                before.map(|(page, _)| page),
                cached.before.as_ref(),
            )
        } else {
            (
                language.pick("Станет", "Proposed"),
                after.map(|(page, _)| page),
                cached.after.as_ref(),
            )
        };
        if let (Some(page), Some(texture)) = (page, texture) {
            let title = tr!(
                language,
                "{heading} — слайд {page}",
                "{heading} — slide {page}"
            );
            ui.label(&title);
            let resolution = texture.resolution_vec2();
            let width = ui.available_width().clamp(1.0, 480.0);
            let size = resolution * (width / resolution.x);
            ui.add(Image::new((texture.id(), size)).alt_text(title));
        } else {
            ui.label(heading);
            ui.weak(language.pick("Слайда нет", "No slide"));
        }
    };
    if ui.available_width() >= 480.0 {
        ui.columns(2, |columns| {
            draw(&mut columns[0], true);
            draw(&mut columns[1], false);
        });
    } else {
        draw(ui, true);
        draw(ui, false);
    }
}

fn texture(ui: &Ui, name: &str, bytes: &[u8]) -> Result<TextureHandle, ()> {
    let png = eframe::icon_data::from_png_bytes(bytes).map_err(|_| ())?;
    let max = ui.ctx().input(|input| input.max_texture_side);
    if png.width == 0 || png.height == 0 || png.width as usize > max || png.height as usize > max {
        return Err(());
    }
    let pixels =
        ColorImage::from_rgba_unmultiplied([png.width as usize, png.height as usize], &png.rgba);
    Ok(ui.ctx().load_texture(name, pixels, TextureOptions::LINEAR))
}

pub(super) fn unavailable(ui: &mut Ui, language: Language) {
    ui.separator();
    ui.weak(language.pick(
        "Не удалось показать слайд. Проверьте текст изменений ниже.",
        "The slide preview is unavailable. Review the text changes below.",
    ));
}
