//! Оптический центр однострочных подписей. Строка egui включает место
//! под выносные элементы. У системного шрифта центр букв может оказаться
//! ниже центра строки даже при одинаковых полях кнопки.

use egui::{Context, FontFamily, epaint::text::FontData};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
};
use std::sync::Arc;

/// Для подписей, которые приложение рисует само в заданном размере.
pub fn control_font(ui: &egui::Ui, size: f32) -> egui::FontId {
    let mut font = egui::TextStyle::Body.resolve(ui.style());
    font.size = size;
    font
}

pub(super) fn controls() -> FontFamily {
    FontFamily::Name("RustOffice controls".into())
}

/// Отдельное семейство сохраняет исходную базовую линию в документах.
/// Копируем только описание начертания, данные шрифта и запасные общие.
pub(super) fn install(ctx: &Context) {
    let family = controls();
    let Some(mut defs) = ctx.fonts(|fonts| {
        let defs = fonts.definitions();
        (!defs.families.contains_key(&family)).then(|| defs.clone())
    }) else {
        return;
    };
    let mut names = defs.families[&FontFamily::Proportional].clone();
    let Some(first) = names.first_mut() else {
        return;
    };
    let face = centered((*defs.font_data[first]).clone());
    *first = format!("controls:{first}");
    defs.font_data.insert(first.clone(), Arc::new(face));
    defs.families.insert(family.clone(), names);
    ctx.set_fonts(defs);
    ctx.all_styles_mut(|style| {
        for font in style.text_styles.values_mut() {
            if font.family == FontFamily::Proportional {
                font.family = family.clone();
            }
        }
    });
}

pub(super) fn centered(mut data: FontData) -> FontData {
    if let Ok(font) = FontRef::from_index(data.bytes(), data.index) {
        let m = font.metrics(Size::unscaled(), LocationRef::default());
        if let (Some(cap), Some(lower)) = (m.cap_height, m.x_height)
            && cap > 0.
            && lower > 0.
            && m.units_per_em > 0
        {
            // Отсчёт от базовой линии. Один центр для цифр, прописных и
            // строчных, чтобы при наборе текст не прыгал от буквы к букве.
            let letters = (cap + lower) / 4.;
            let line = (m.ascent + m.descent - m.leading) / 2.;
            data.tweak.y_offset_factor =
                ((letters - line) / f32::from(m.units_per_em)).clamp(-0.1, 0.1);
        }
    }
    data
}
