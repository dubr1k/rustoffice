//! Встроенная калибровка плоского чертежа. Масштаб из одной области нельзя
//! переносить на весь лист, если другая область задаёт иное отношение.

use hayro_interpret::hayro_syntax::object::{Array, Dict, Name, Object, String as Text};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Point, Rect};
use ro_pdf::DrawingScale;

use super::geometry::{bounds, to_page};
use super::string::decode;

const MAX_VIEWS: usize = 64;

pub(super) fn read(page: &Page<'_>) -> DrawingScale {
    let raw = page.raw();
    if raw.contains_key("RustOfficeDrawingResized") {
        return DrawingScale::Resized;
    }
    // Геометрия листа в редакторе предполагает единицу 1/72 дюйма.
    if raw.contains_key("UserUnit") && raw.get::<f64>("UserUnit") != Some(1.) {
        return DrawingScale::Manual;
    }
    if !raw.contains_key("VP") {
        return DrawingScale::Unknown;
    }
    viewports(page).map_or(DrawingScale::Manual, DrawingScale::Ratio)
}

fn viewports(page: &Page<'_>) -> Option<f64> {
    let views = page.raw().get::<Array<'_>>("VP")?;
    let count = views.raw_iter().take(MAX_VIEWS + 1).count();
    if !(1..=MAX_VIEWS).contains(&count) {
        return None;
    }
    let (width, height) = page.render_dimensions();
    let sheet = ro_pdf::Rect::new(0., 0., width, height);
    let transform = to_page(page);
    let mut resolved = views.iter::<Object<'_>>();
    let mut found: Option<f64> = None;
    for _ in 0..count {
        let view = resolved.next()?.into_dict()?;
        if !has_type(&view, "Type", "Viewport") {
            return None;
        }
        if view.contains_key("BBox") {
            let [x0, y0, x1, y1] = view.get::<[f64; 4]>("BBox")?;
            let frame = bounds(transform, Rect::new(x0, y0, x1, y1).abs());
            if !frame.is_finite() || frame.width <= 0. || frame.height <= 0. {
                return None;
            }
            if !frame.intersects(&sheet) {
                continue;
            }
        }
        let measure = view.get::<Dict<'_>>("Measure")?;
        if !has_type(&measure, "Type", "Measure") || !has_type(&measure, "Subtype", "RL") {
            return None;
        }
        // Разные единицы осей требуют отдельной калибровки.
        if measure.contains_key("CYX") && measure.get::<f64>("CYX") != Some(1.) {
            return None;
        }
        let text = measure.get::<Text<'_>>("R")?;
        if text.as_bytes().len() > 256 {
            return None;
        }
        let scale = ratio(&decode(text.as_bytes()))?;
        if found.is_some_and(|known| (known - scale).abs() > known * 1e-9) {
            return None;
        }
        // Если PDF описывает коэффициенты осей, проверяем их независимо.
        // Величина C переводит единицу координат файла в первую единицу U.
        for (axis, dx, dy) in [("X", 1., 0.), ("Y", 0., 1.)] {
            if measure.contains_key(axis) {
                let lengths = measure.get::<Array<'_>>(axis)?;
                let first = lengths.iter::<Object<'_>>().next()?.into_dict()?;
                let factor = first.get::<f64>("C")?;
                let name = first.get::<Text<'_>>("U")?;
                if name.as_bytes().len() > 64 {
                    return None;
                }
                let unit = millimeters(&decode(name.as_bytes()))?;
                let point = transform * Point::new(dx, dy);
                let paper = point.distance(transform * Point::ZERO) * 25.4 / 72.;
                if !paper.is_finite()
                    || paper <= 0.
                    || !factor.is_finite()
                    || (factor * unit - paper * scale).abs() > paper * scale * 0.001
                {
                    return None;
                }
            }
        }
        found = Some(scale);
    }
    found
}

fn has_type(dict: &Dict<'_>, key: &str, name: &str) -> bool {
    !dict.contains_key(key)
        || dict
            .get::<Name<'_>>(key)
            .is_some_and(|value| value.as_str() == name)
}

/// Числа без единиц допустимы только попарно. Не додумываем единицы
/// и не принимаем часть неоднозначной записи, например дробь или диапазон.
fn ratio(text: &str) -> Option<f64> {
    let (left, right) = text.split_once([':', '='])?;
    let (left, paper) = length(left)?;
    let (right, real) = length(right)?;
    let scale = match (paper, real) {
        ("", "") => right / left,
        _ => right * millimeters(real)? / (left * millimeters(paper)?),
    };
    (0.0001..=10_000_000.).contains(&scale).then_some(scale)
}

fn length(text: &str) -> Option<(f64, &str)> {
    let text = text.trim();
    let split = text
        .find(|ch: char| !ch.is_ascii_digit() && !matches!(ch, '.' | ','))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    if number.is_empty() || number.len() > 16 || number.ends_with(['.', ',']) {
        return None;
    }
    let value = number.replace(',', ".").parse::<f64>().ok()?;
    (value > 0. && value.is_finite()).then_some((value, unit.trim()))
}

fn millimeters(unit: &str) -> Option<f64> {
    Some(match unit.trim().to_lowercase().as_str() {
        "mm" | "мм" | "millimeters" | "millimeter" | "millimetre" | "millimetres" => 1.,
        "cm" | "см" | "centimeters" | "centimeter" | "centimetre" | "centimetres" => 10.,
        "m" | "м" | "meters" | "meter" | "metres" | "metre" => 1000.,
        "km" | "км" | "kilometers" | "kilometer" | "kilometres" | "kilometre" => 1_000_000.,
        "in" | "inch" | "inches" | "\"" | "″" => 25.4,
        "ft" | "foot" | "feet" | "'" | "′" => 304.8,
        "yd" | "yard" | "yards" => 914.4,
        "mi" | "mile" | "miles" => 1_609_344.,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_explicit_and_unambiguous() {
        assert_eq!(ratio("1 см = 2 м"), Some(200.));
        assert_eq!(ratio("2,5mm = 1cm"), Some(4.));
        assert_eq!(ratio("1 : 25.5"), Some(25.5));
        for text in [
            "NaN:2",
            "1:9e3",
            "0:2",
            "1:1:100",
            "1m=10",
            "1:3ft",
            "1 m = -4 m",
            "1:10000001",
            "0.5.0m:2m",
        ] {
            assert_eq!(ratio(text), None, "{text}");
        }
    }
}
