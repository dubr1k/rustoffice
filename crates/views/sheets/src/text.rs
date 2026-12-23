//! Как значение помещается в ячейку и остаётся читаемым.

use egui::Color32;
use ro_calc::{coerce, numeric};
use ro_i18n::Language;

/// Число в общем формате округляется под ширину, как в Excel. Решётка
/// означает, что не помещается даже целая часть.
pub(crate) fn fit_number(
    number: f64,
    language: Language,
    fits: &mut dyn FnMut(&str) -> bool,
) -> Option<String> {
    let whole = number.abs().log10().floor().max(0.0) as i32 + 1;
    for decimals in (0..=9).rev() {
        if whole + decimals > 15 {
            continue;
        }
        let scale = 10_f64.powi(decimals);
        let rounded = numeric::round15((number * scale).round() / scale);
        // Округление до нуля скрыло бы маленькое число.
        if rounded == 0.0 && number != 0.0 {
            return None;
        }
        let text = coerce::to_text(&ro_calc::Value::Number(rounded), language).ok()?;
        if fits(&text) {
            return Some(text.to_string());
        }
    }
    None
}

fn luminance(color: Color32) -> f32 {
    let part = |value: u8| (f32::from(value) / 255.0).powf(2.2);
    0.2126 * part(color.r()) + 0.7152 * part(color.g()) + 0.0722 * part(color.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Цвет текста из файла на фоне окна. Тёмный текст на тёмной теме осветляется
/// только на экране.
pub(crate) fn readable(color: Color32, background: Color32) -> Color32 {
    let target = match luminance(background) > 0.2 {
        true => Color32::BLACK,
        false => Color32::WHITE,
    };
    let mut current = color;
    for step in 1..=10 {
        if contrast(current, background) >= 4.0 {
            break;
        }
        current = color.lerp_to_gamma(target, step as f32 / 10.0);
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_lose_decimals_before_hashes() {
        let fit = |number, width: usize| {
            fit_number(number, Language::Russian, &mut |text| {
                text.chars().count() <= width
            })
        };
        assert_eq!(fit(1.0 / 3.0, 6).as_deref(), Some("0,3333"));
        assert_eq!(
            fit(1234.5678, 5).as_deref(),
            Some("1235").or(Some("1234,6"))
        );
        assert_eq!(fit(123456.0, 4), None);
        assert_eq!(fit(0.00001, 4), None);
    }

    #[test]
    fn dark_text_is_readable_on_dark_background() {
        let dark = Color32::from_rgb(0x1A, 0x1C, 0x1E);
        let blue = Color32::from_rgb(0, 0, 0x80);
        assert!(contrast(readable(blue, dark), dark) >= 4.0);
        assert_eq!(readable(blue, Color32::WHITE), blue);
    }
}
