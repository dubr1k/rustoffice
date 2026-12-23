//! Длины, доли и цвета.

use ro_codecs::measure;

/// Длина в пунктах.
pub fn points(text: &str) -> Option<f64> {
    measure::points(text.trim())
}

/// Длина в двадцатых долях пункта.
pub fn twips(text: &str) -> Option<i32> {
    points(text).map(|size| (size * 20.0).round() as i32)
}

pub fn percent(text: &str) -> Option<f64> {
    measure::percent(text.trim())
}

/// Цвет вида `#1f4e79`. `None` — прозрачный или записан неверно.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

pub fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Длина для записи из двадцатых долей пункта.
pub fn length(twips: i32) -> String {
    let text = format!("{:.2}", f64::from(twips) / 20.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}pt")
}

/// Линия вида `0.5pt solid #000000`: толщина в пунктах, рисунок и цвет.
pub fn line(text: &str) -> Option<(f64, String, Option<[u8; 3]>)> {
    let (mut width, mut stroke, mut own) = (None, None, None);
    for word in text.split_whitespace() {
        if let Some(size) = points(word) {
            width = Some(size);
        } else if word.starts_with('#') {
            own = color(word);
        } else {
            match word {
                "none" | "hidden" => return None,
                "thin" => width = Some(0.75),
                "medium" => width = Some(1.5),
                "thick" => width = Some(2.25),
                other => stroke = Some(other.to_owned()),
            }
        }
    }
    let stroke = stroke.unwrap_or_else(|| "solid".to_owned());
    let width = width.filter(|width| *width > 0.0)?;
    Some((width, stroke, own))
}

/// Обрезка `rect(сверху, справа, снизу, слева)` в стотысячных долях.
pub fn crop(clip: &str, (width, height): (f64, f64)) -> [i32; 4] {
    let inner = clip.strip_prefix("rect(");
    let inner = inner.and_then(|rest| rest.strip_suffix(')'));
    let words = inner.unwrap_or_default().split([',', ' ']);
    let words = words.filter(|word| !word.is_empty());
    let sides: Vec<f64> = words.map(|word| points(word).unwrap_or(0.0)).collect();
    let [top, right, bottom, left] = sides[..] else {
        return [0; 4];
    };
    let share = |size: f64, whole: f64| {
        let share = size / whole.max(1.0) * 100_000.0;
        share.clamp(-90_000.0, 90_000.0) as i32
    };
    [
        share(left, width),
        share(top, height),
        share(right, width),
        share(bottom, height),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read() {
        assert_eq!(twips("2.54cm"), Some(1440));
        assert_eq!(twips("-0.25in"), Some(-360));
        assert_eq!((twips("normal"), twips("infcm")), (None, None));
        assert_eq!(percent("58%"), Some(58.0));
        assert_eq!(color("#1F4e79"), Some([0x1F, 0x4E, 0x79]));
        assert_eq!((color("transparent"), color("#яяя")), (None, None));
        assert_eq!(length(-355), "-17.75pt");
        let (width, stroke, color) = line("0.5pt double #ff0000").unwrap();
        assert_eq!(
            (width, stroke.as_str(), color),
            (0.5, "double", Some([255, 0, 0]))
        );
        assert!(line("none").is_none());
    }
}
