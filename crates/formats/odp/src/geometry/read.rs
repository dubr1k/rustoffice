//! Готовые фигуры OpenDocument в контуры модели.

use std::collections::HashMap;

use ro_codecs::xml::NodeId;
use ro_odf::Part;
use ro_shapes::{Geometry, Segment, Shade, preset_names};
use ro_slides::EMU_PER_POINT;

use super::formula::Values;
use super::path::{custom, quadratic, sweep};

/// Точек в контуре и слов в пути. У настоящих фигур их сотни.
const MAX_WORDS: usize = 200_000;
/// Сторона поля, в котором заданы готовые фигуры.
const FIELD: f64 = 21_600.0;

/// Фигуры, у которых в Office есть точно такая же.
const SAME: [(&str, &str); 34] = [
    ("rectangle", "rect"),
    ("mso-spt202", "rect"),
    ("ellipse", "ellipse"),
    ("diamond", "diamond"),
    ("right-triangle", "rtTriangle"),
    ("flowchart-process", "flowChartProcess"),
    ("flowchart-alternate-process", "flowChartAlternateProcess"),
    ("flowchart-decision", "flowChartDecision"),
    ("flowchart-data", "flowChartInputOutput"),
    ("flowchart-predefined-process", "flowChartPredefinedProcess"),
    ("flowchart-internal-storage", "flowChartInternalStorage"),
    ("flowchart-document", "flowChartDocument"),
    ("flowchart-multidocument", "flowChartMultidocument"),
    ("flowchart-terminator", "flowChartTerminator"),
    ("flowchart-preparation", "flowChartPreparation"),
    ("flowchart-manual-input", "flowChartManualInput"),
    ("flowchart-manual-operation", "flowChartManualOperation"),
    ("flowchart-connector", "flowChartConnector"),
    ("flowchart-off-page-connector", "flowChartOffpageConnector"),
    ("flowchart-card", "flowChartPunchedCard"),
    ("flowchart-punched-tape", "flowChartPunchedTape"),
    ("flowchart-summing-junction", "flowChartSummingJunction"),
    ("flowchart-or", "flowChartOr"),
    ("flowchart-collate", "flowChartCollate"),
    ("flowchart-sort", "flowChartSort"),
    ("flowchart-extract", "flowChartExtract"),
    ("flowchart-merge", "flowChartMerge"),
    ("flowchart-stored-data", "flowChartOnlineStorage"),
    ("flowchart-delay", "flowChartDelay"),
    ("flowchart-sequential-access", "flowChartMagneticTape"),
    ("flowchart-magnetic-disk", "flowChartMagneticDisk"),
    ("flowchart-direct-access-storage", "flowChartMagneticDrum"),
    ("flowchart-display", "flowChartDisplay"),
    ("line", "line"),
];

/// Геометрия элемента `draw:enhanced-geometry` на фигуре размером в EMU.
pub(crate) fn enhanced(part: &Part, node: NodeId, (width, height): (i64, i64)) -> Geometry {
    let text = |name: &str| part.attribute(node, name).unwrap_or_default();
    let modifiers = text("draw:modifiers");
    let modifiers = modifiers.split([' ', ',']).filter(|word| !word.is_empty());
    let modifiers: Vec<f64> = modifiers.map(|word| word.parse().unwrap_or(0.0)).collect();
    let kind = text("draw:type");
    if let Some(known) = preset(&kind, &modifiers) {
        return known;
    }
    let numbers = text("svg:viewBox");
    let numbers = numbers.split([' ', ',']).filter(|word| !word.is_empty());
    let numbers: Vec<f64> = numbers.filter_map(|word| word.parse().ok()).collect();
    // Формулы считают размер фигуры в сотых долях миллиметра.
    let fine = |emu: i64| (emu as f64 / EMU_PER_POINT as f64 * 2540.0 / 72.0).max(1.0);
    let logic = (fine(width), fine(height));
    let view = match numbers[..] {
        [left, top, width, height] if width > 0.0 && height > 0.0 => [left, top, width, height],
        [..] if numbers.len() == 4 => [0.0, 0.0, logic.0, logic.1],
        _ => [0.0, 0.0, FIELD, FIELD],
    };
    let equations = part.children(node, "draw:equation").filter_map(|own| {
        let name = part.attribute(own, "draw:name")?;
        Some((name, part.attribute(own, "draw:formula")?))
    });
    let mut values = Values {
        modifiers,
        equations: equations.collect(),
        known: HashMap::from([
            ("left", view[0]),
            ("top", view[1]),
            ("right", view[0] + view[2]),
            ("bottom", view[1] + view[3]),
            ("width", view[2]),
            ("height", view[3]),
            ("logwidth", logic.0),
            ("logheight", logic.1),
            ("xstretch", 0.0),
            ("ystretch", 0.0),
            ("hasstroke", 1.0),
            ("hasfill", 1.0),
            ("pi", std::f64::consts::PI),
        ]),
        ready: HashMap::new(),
    };
    let figures = figures(&text("draw:enhanced-path"), &mut values);
    let area = text("draw:text-areas");
    let area: Vec<f64> = words(&area)
        .iter()
        .take(4)
        .map(|word| values.word(word))
        .collect();
    let area = <[f64; 4]>::try_from(area).ok().map(|area| {
        // Область текста модель считает в размерах самой фигуры.
        let across = |value: f64| (value - view[0]) / view[2] * width as f64;
        let down = |value: f64| (value - view[1]) / view[3] * height as f64;
        let area = [
            across(area[0]),
            down(area[1]),
            across(area[2]),
            down(area[3]),
        ];
        area.map(|value| (value.round() as i64).to_string())
    });
    custom(&figures, view, area).unwrap_or_default()
}

fn preset(kind: &str, modifiers: &[f64]) -> Option<Geometry> {
    if let Some(name) = kind.strip_prefix("ooxml-") {
        if !preset_names().contains(&name) {
            return None;
        }
        let known = Geometry::preset(name).adjustments().into_iter();
        let own = known
            .zip(modifiers)
            .map(|((name, usual), own)| (name, usual, own.round() as i64));
        return Some(Geometry::Preset {
            name: name.to_owned(),
            adjust: own
                .filter(|(_, usual, own)| usual != own)
                .map(|(name, _, own)| (name, own))
                .collect(),
        });
    }
    let share = |usual: f64, limit: i64| {
        let own = modifiers.first().copied().unwrap_or(usual);
        ((own / FIELD * 100_000.0).round() as i64).clamp(0, limit)
    };
    let adjusted = |name: &str, value: i64| Geometry::Preset {
        name: name.to_owned(),
        adjust: vec![("adj".to_owned(), value)],
    };
    match kind {
        "round-rectangle" => Some(adjusted("roundRect", share(3600.0, 50_000))),
        "isosceles-triangle" => Some(adjusted("triangle", share(10_800.0, 100_000))),
        _ => {
            let known = SAME.iter().find(|(own, _)| *own == kind);
            known.map(|(_, name)| Geometry::preset(name))
        }
    }
}

/// Слова пути: команды, числа, `$0` и `?f1`.
fn words(text: &str) -> Vec<&str> {
    let mut output = Vec::new();
    let mut rest = text;
    while output.len() < MAX_WORDS {
        rest = rest.trim_start_matches(|symbol: char| symbol == ',' || symbol.is_whitespace());
        let Some(first) = rest.chars().next() else {
            break;
        };
        let tail = &rest[first.len_utf8()..];
        let is_name = |symbol: char| symbol.is_alphanumeric() || symbol == '_';
        let is_number = |symbol: char| symbol.is_ascii_digit() || symbol == '.';
        let length = match first {
            '?' => tail.find(|symbol| !is_name(symbol)),
            '$' | '-' | '+' | '.' | '0'..='9' => tail.find(|symbol| !is_number(symbol)),
            _ => Some(0),
        };
        let end = first.len_utf8() + length.unwrap_or(tail.len());
        output.push(&rest[..end]);
        rest = &rest[end..];
    }
    output
}

/// Сколько чисел берёт команда за раз.
fn size(command: char) -> usize {
    match command {
        'M' | 'L' | 'X' | 'Y' => 2,
        'Q' | 'G' => 4,
        'C' | 'T' | 'U' => 6,
        'A' | 'B' | 'V' | 'W' => 8,
        _ => 0,
    }
}

type Figures = Vec<(Vec<Segment>, Shade, bool)>;

fn figures(path: &str, values: &mut Values) -> Figures {
    let mut output = Figures::new();
    let mut own = (Vec::new(), Shade::Normal, true);
    let mut at = (0.0, 0.0);
    let mut command = ' ';
    let mut numbers: Vec<f64> = Vec::new();
    let mut count = 0_usize;
    for word in words(path) {
        let first = word.chars().next().unwrap_or(' ');
        if !first.is_ascii_alphabetic() {
            numbers.push(values.word(word));
            let need = size(command);
            if need > 0 && numbers.len() == need {
                draw(command, count, &numbers, &mut at, &mut own.0);
                numbers.clear();
                count += 1;
            }
            continue;
        }
        (command, count) = (first, 0);
        numbers.clear();
        match command {
            'Z' => own.0.push(Segment::Close),
            'N' => output.push(std::mem::replace(
                &mut own,
                (Vec::new(), Shade::Normal, true),
            )),
            'F' => own.1 = Shade::None,
            'S' => own.2 = false,
            'H' => own.1 = Shade::Darken,
            'I' => own.1 = Shade::DarkenLess,
            'J' => own.1 = Shade::Lighten,
            'K' => own.1 = Shade::LightenLess,
            _ => {}
        }
    }
    output.push(own);
    output
}

fn draw(
    command: char,
    count: usize,
    numbers: &[f64],
    at: &mut (f64, f64),
    output: &mut Vec<Segment>,
) {
    let end = (numbers[numbers.len() - 2], numbers[numbers.len() - 1]);
    // Начало дуги соединяется с прежней точкой линией или открывает контур.
    let begin = |is_new: bool, (x, y): (f64, f64), output: &mut Vec<Segment>| {
        output.push(match is_new || output.is_empty() {
            true => Segment::Move(x, y),
            false => Segment::Line(x, y),
        });
    };
    match command {
        'M' if count == 0 => output.push(Segment::Move(end.0, end.1)),
        'M' | 'L' => output.push(Segment::Line(end.0, end.1)),
        'C' => {
            if let Ok(points) = numbers.try_into() {
                output.push(Segment::Cubic(points));
            }
        }
        'Q' => output.push(quadratic(*at, (numbers[0], numbers[1]), end)),
        'X' | 'Y' => {
            // Четверть эллипса. Касательные в начале чередуются.
            let is_across = (command == 'X') == count.is_multiple_of(2);
            let pull = 0.552_284_75;
            let (dx, dy) = (end.0 - at.0, end.1 - at.1);
            output.push(Segment::Cubic(match is_across {
                true => [
                    at.0 + dx * pull,
                    at.1,
                    end.0,
                    end.1 - dy * pull,
                    end.0,
                    end.1,
                ],
                false => [
                    at.0,
                    at.1 + dy * pull,
                    end.0 - dx * pull,
                    end.1,
                    end.0,
                    end.1,
                ],
            }));
        }
        'T' | 'U' => {
            let center = (numbers[0], numbers[1]);
            let radii = (numbers[2], numbers[3]);
            let (start, stop) = (numbers[4].to_radians(), numbers[5].to_radians());
            let mut angle = stop - start;
            if angle < 0.0 {
                angle += std::f64::consts::TAU;
            }
            let place = |angle: f64| {
                (
                    center.0 + radii.0 * angle.cos(),
                    center.1 + radii.1 * angle.sin(),
                )
            };
            begin(command == 'U', place(start), output);
            sweep(center, radii, start, angle, output);
            *at = place(start + angle);
            return;
        }
        'A' | 'B' | 'V' | 'W' => {
            let center = (
                (numbers[0] + numbers[2]) / 2.0,
                (numbers[1] + numbers[3]) / 2.0,
            );
            let radii = (
                (numbers[2] - numbers[0]).abs() / 2.0,
                (numbers[3] - numbers[1]).abs() / 2.0,
            );
            if radii.0 == 0.0 || radii.1 == 0.0 {
                return;
            }
            let angle = |x: f64, y: f64| ((y - center.1) / radii.1).atan2((x - center.0) / radii.0);
            let start = angle(numbers[4], numbers[5]);
            let mut turn = angle(end.0, end.1) - start;
            let is_clockwise = matches!(command, 'V' | 'W');
            if is_clockwise && turn <= 0.0 {
                turn += std::f64::consts::TAU;
            } else if !is_clockwise && turn >= 0.0 {
                turn -= std::f64::consts::TAU;
            }
            let place = |angle: f64| {
                (
                    center.0 + radii.0 * angle.cos(),
                    center.1 + radii.1 * angle.sin(),
                )
            };
            begin(matches!(command, 'B' | 'V'), place(start), output);
            sweep(center, radii, start, turn, output);
            *at = place(start + turn);
            return;
        }
        'G' => {
            // Дуга Office: радиусы, начальный угол и поворот.
            let radii = (numbers[0], numbers[1]);
            let (start, turn) = (numbers[2].to_radians(), numbers[3].to_radians());
            let center = (at.0 - radii.0 * start.cos(), at.1 - radii.1 * start.sin());
            sweep(center, radii, start, turn, output);
            let stop = start + turn;
            *at = (
                center.0 + radii.0 * stop.cos(),
                center.1 + radii.1 * stop.sin(),
            );
            return;
        }
        _ => return,
    }
    *at = end;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        Values {
            modifiers: vec![5400.0],
            equations: HashMap::from([("f0".to_owned(), "21600-$0".to_owned())]),
            known: HashMap::new(),
            ready: HashMap::new(),
        }
    }

    #[test]
    fn a_path_uses_formulas() {
        let own = figures("M $0 0 L?f0 0 21600 100 Z N F M0,0L1,1", &mut values());
        assert_eq!(own.len(), 2);
        assert_eq!(own[0].0[1], Segment::Line(16_200.0, 0.0));
        assert_eq!(own[0].0[2], Segment::Line(21_600.0, 100.0));
        assert_eq!(own[1].1, Shade::None);
    }

    #[test]
    fn an_ellipse_is_closed() {
        let own = figures("U 10800 10800 10800 10800 0 360 Z N", &mut values());
        assert_eq!(own[0].0.len(), 6);
        assert_eq!(own[0].0[0], Segment::Move(21_600.0, 10_800.0));
    }

    #[test]
    fn office_names_are_kept() {
        let own = preset("ooxml-roundRect", &[25_000.0]);
        let Some(Geometry::Preset { name, adjust }) = own else {
            panic!("ожидалась готовая фигура");
        };
        assert_eq!((name.as_str(), adjust.len()), ("roundRect", 1));
        assert_eq!(preset("rectangle", &[]), Some(Geometry::preset("rect")));
        assert_eq!(preset("ooxml-unknown", &[]), None);
    }
}
