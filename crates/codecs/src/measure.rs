//! Числа с единицами и знаком процента.

/// Пункты из записи вроде `1.5cm`. `None` — это не длина с единицей.
pub fn points(value: &str) -> Option<f64> {
    const UNITS: [(&str, f64); 7] = [
        ("mm", 72.0 / 25.4),
        ("cm", 72.0 / 2.54),
        ("in", 72.0),
        ("pt", 1.0),
        ("pc", 12.0),
        ("pi", 12.0),
        ("px", 0.75),
    ];
    let mut units = UNITS.iter();
    let (number, size) = units.find_map(|(unit, size)| Some((value.strip_suffix(unit)?, size)))?;
    Some(plain(number)? * size)
}

/// Число перед знаком процента.
pub fn percent(value: &str) -> Option<f64> {
    plain(value.strip_suffix('%')?)
}

/// Только цифры, минус и точка: `inf` и `1e9` числами документа не бывают.
pub fn plain(text: &str) -> Option<f64> {
    let is_plain = |symbol: char| symbol.is_ascii_digit() || symbol == '.' || symbol == '-';
    let number: f64 = text.chars().all(is_plain).then(|| text.parse().ok())??;
    (number.abs() < 1e9).then_some(number)
}

/// Целое число для атрибута.
pub fn whole(value: f64) -> String {
    (value.round() as i64).to_string()
}
