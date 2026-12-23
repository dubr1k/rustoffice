//! Длины и углы между OpenDocument и моделью слайдов.

use ro_odf::units::points;
use ro_slides::EMU_PER_POINT;

/// Единиц модели в градусе.
pub(crate) const DEGREE: f64 = 60_000.0;
/// Полный оборот в единицах модели.
pub(crate) const TURN: i64 = 21_600_000;

/// Длина в EMU.
pub(crate) fn emu(text: &str) -> Option<i64> {
    points(text).map(|size| (size * EMU_PER_POINT as f64).round() as i64)
}

/// Длина для записи. Четырёх знаков хватает, чтобы вернуть то же число EMU.
pub(crate) fn length(emu: i64) -> String {
    let text = format!("{:.5}", emu as f64 / EMU_PER_POINT as f64);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}pt")
}

/// Доля вида `50%` в стотысячных.
pub(crate) fn share(text: &str) -> Option<i32> {
    let own = ro_odf::units::percent(text)?;
    Some((own * 1000.0).round().clamp(-1e9, 1e9) as i32)
}

/// Угол в градусах. Без единицы это десятые доли градуса.
pub(crate) fn degrees(text: &str) -> Option<f64> {
    let text = text.trim();
    let units = [
        ("deg", 1.0),
        ("grad", 0.9),
        ("rad", 180.0 / std::f64::consts::PI),
    ];
    for (unit, size) in units {
        if let Some(number) = text.strip_suffix(unit) {
            return number.trim().parse::<f64>().ok().map(|own| own * size);
        }
    }
    text.parse::<f64>().ok().map(|own| own / 10.0)
}

/// Угол модели в пределах одного оборота.
pub(crate) fn turn(degrees: f64) -> i64 {
    ((degrees * DEGREE).round() as i64).rem_euclid(TURN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_survive() {
        for own in [0, 1, 12_699, 914_400, -360_001, 12_192_000] {
            assert_eq!(emu(&length(own)), Some(own));
        }
        assert_eq!(emu("2.54cm"), Some(914_400));
        assert_eq!(degrees("450"), Some(45.0));
        assert_eq!(degrees("45deg"), Some(45.0));
        assert_eq!(turn(-90.0), 16_200_000);
    }
}
