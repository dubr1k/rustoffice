//! Ширина столбцов: в файле она в знаках, в программе — в пунктах.

const POINTS_PER_PIXEL: f64 = 0.75;
/// Ширина цифры в долях кегля.
const DIGITS: &[(&[&str], f64)] = &[
    (&["verdana"], 0.636),
    (&["georgia"], 0.614),
    (&["courier new", "courier new cyr"], 0.6),
    (
        &[
            "arial",
            "arial cyr",
            "helvetica",
            "liberation sans",
            "microsoft sans serif",
            "ms sans serif",
            "century gothic",
            "century schoolbook",
        ],
        0.556,
    ),
    (
        &[
            "cambria",
            "malgun gothic",
            "맑은 고딕",
            "yu gothic",
            "游ゴシック",
        ],
        0.554,
    ),
    (&["tahoma"], 0.546),
    (&["segoe ui"], 0.539),
    // У этих шрифтов цифра занимает половину клетки, целой на экране.
    (
        &[
            "simsun",
            "宋体",
            "ms pgothic",
            "ｍｓ ｐゴシック",
            "pmingliu",
            "新細明體",
        ],
        0.53,
    ),
    (&["trebuchet ms"], 0.524),
    (
        &["times new roman", "times new roman cyr", "liberation serif"],
        0.5,
    ),
];
/// Calibri и шрифты, которых нет в списке.
const USUAL: f64 = 0.507;

/// Ширина цифры шрифта книги в точках: в таких цифрах Excel меряет столбцы.
/// У Calibri 11 их семь.
pub fn digit(font: &str, size: f64) -> f64 {
    let name = font.to_lowercase();
    let known = DIGITS
        .iter()
        .find(|(names, _)| names.contains(&name.as_str()));
    let share = known.map_or(USUAL, |(_, share)| *share);
    (share * size / POINTS_PER_PIXEL).round().clamp(1.0, 100.0)
}

/// Ширина столбца из единиц Excel, то есть числа цифр, в пункты.
pub fn width_points(characters: f64, digit: f64) -> f64 {
    ((256.0 * characters + (128.0 / digit).trunc()) / 256.0 * digit).trunc() * POINTS_PER_PIXEL
}

/// Обратный перевод.
pub fn width_characters(points: f64, digit: f64) -> f64 {
    (points / POINTS_PER_PIXEL / digit * 256.0).round() / 256.0
}

/// Ширина столбца на столько цифр: с полями и до восьми точек, как в Excel.
pub fn width_base(characters: f64, digit: f64) -> f64 {
    ((characters * digit + 5.0) / 8.0).ceil() * 8.0 * POINTS_PER_PIXEL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_of_common_fonts_are_as_in_excel() {
        for (font, size, wanted) in [
            ("Calibri", 11.0, 7.0),
            ("Calibri", 12.0, 8.0),
            ("Arial", 10.0, 7.0),
            ("Arial", 11.0, 8.0),
            ("Verdana", 10.0, 8.0),
            ("Times New Roman", 12.0, 8.0),
            ("宋体", 11.0, 8.0),
            ("Незнакомый", 11.0, 7.0),
        ] {
            assert_eq!(digit(font, size), wanted, "{font} {size}");
        }
    }

    #[test]
    fn widths_survive_the_file() {
        assert_eq!((width_base(8.0, 7.0), width_base(8.0, 8.0)), (48.0, 54.0));
        for digit in [6.0, 7.0, 8.0, 9.0] {
            for pixels in 1..300 {
                let points = f64::from(pixels) * POINTS_PER_PIXEL;
                assert_eq!(width_points(width_characters(points, digit), digit), points);
            }
        }
    }
}
