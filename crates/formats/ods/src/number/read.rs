//! Код Excel из описания OpenDocument.

use ro_codecs::xml::NodeId;
use ro_odf::units::color;
use ro_odf::{Part, Scope, Style, Styles};

use super::{COLORS, locale};

const FAMILIES: [&str; 7] = [
    "number-style",
    "currency-style",
    "percentage-style",
    "date-style",
    "time-style",
    "boolean-style",
    "text-style",
];

/// Знаков после точки больше тридцати Excel не принимает.
const MAX_DIGITS: i64 = 30;

fn find<'a>(styles: &'a Styles, scope: Scope, name: &str) -> Option<&'a Style> {
    let mut families = FAMILIES.iter();
    families.find_map(|family| styles.find(scope, family, name))
}

/// Код стиля с этим именем вместе с разделами по условиям.
pub(crate) fn code(styles: &Styles, scope: Scope, name: &str) -> Option<String> {
    let main = find(styles, scope, name)?;
    let part = styles.part(main.scope);
    let mut output = String::new();
    let maps: Vec<(String, String)> = part
        .children(main.node, "style:map")
        .filter_map(|node| {
            let condition = part.attribute(node, "style:condition")?;
            let condition = condition.trim().strip_prefix("value()")?.trim();
            let own = part.attribute(node, "style:apply-style-name")?;
            Some((condition.replace("!=", "<>"), own))
        })
        .take(3)
        .collect();
    // Обычные условия разделов Excel понимает и без записи.
    let conditions: Vec<&str> = maps
        .iter()
        .map(|(condition, _)| condition.as_str())
        .collect();
    let is_usual = matches!(
        conditions[..],
        [">=0"] | [">0"] | [">0", "<0"] | [">0", "<0", "=0"]
    );
    for (condition, own) in &maps {
        let Some(style) = find(styles, scope, own) else {
            continue;
        };
        if !is_usual {
            output += &format!("[{condition}]");
        }
        output += &section(styles.part(style.scope), style);
        output.push(';');
    }
    Some(output + &section(part, main))
}

fn section(part: &Part, style: &Style) -> String {
    let mut output = String::new();
    let family = part.name(style.node).1;
    if let Some(color) = style.get("text", "fo:color").and_then(color)
        && let Some((name, _)) = COLORS.iter().find(|(_, own)| *own == color)
    {
        output += &format!("[{name}]");
    }
    let language = style.own("number:language");
    let is_date = matches!(family, "date-style" | "time-style");
    if let Some(number) = language
        .filter(|_| is_date)
        .and_then(|language| locale::number(language, style.own("number:country")))
    {
        output += &format!("[$-{number:X}]");
    }
    // Первая единица времени копится сверх суток.
    let mut overflows = style.own("number:truncate-on-overflow") == Some("false");
    for node in part.elements(style.node) {
        let ("number", name) = part.name(node) else {
            continue;
        };
        let is_long = part.attribute(node, "number:style").as_deref() == Some("long");
        let pick = |short: &str, long: &str| (if is_long { long } else { short }).to_owned();
        let mut own = match name {
            "text" => {
                let text = part.text(node);
                match family {
                    "percentage-style" => percent(&text),
                    _ => literal(&text),
                }
            }
            "text-content" => "@".to_owned(),
            "boolean" => "General".to_owned(),
            "number" => number(part, node),
            "scientific-number" => scientific(part, node),
            "fraction" => fraction(part, node),
            "currency-symbol" => currency(part, node),
            "day" => pick("d", "dd"),
            "month" => match part.flag(node, "number:textual") {
                true => pick("mmm", "mmmm"),
                false => pick("m", "mm"),
            },
            "year" => pick("yy", "yyyy"),
            "day-of-week" => pick("ddd", "dddd"),
            "hours" => pick("h", "hh"),
            "minutes" => pick("m", "mm"),
            "seconds" => pick("s", "ss"),
            "am-pm" => "AM/PM".to_owned(),
            _ => String::new(),
        };
        if matches!(name, "hours" | "minutes" | "seconds") {
            if std::mem::take(&mut overflows) {
                own = format!("[{own}]");
            }
            let places = digits(part, node, "number:decimal-places").unwrap_or(0);
            if name == "seconds" && places > 0 {
                own += &format!(".{}", "0".repeat(places.min(3)));
            }
        }
        output += &own;
    }
    match output.is_empty() {
        // Пустой раздел прячет значение, а целиком пустой код Excel не примет.
        true if family != "text-style" => "\"\"".to_owned(),
        _ => output,
    }
}

fn digits(part: &Part, node: NodeId, name: &str) -> Option<usize> {
    let number = part.number(node, name)?;
    Some(number.clamp(0, MAX_DIGITS) as usize)
}

/// Текст, который Excel не примет за код.
fn literal(text: &str) -> String {
    let is_plain = |symbol: char| "$-+/():!^&'~{}<>= ".contains(symbol);
    let mut output = String::new();
    let mut quoted = String::new();
    let close = |output: &mut String, quoted: &mut String| {
        if !quoted.is_empty() {
            *output += &format!("\"{quoted}\"");
            quoted.clear();
        }
    };
    for symbol in text.chars().filter(|symbol| !symbol.is_control()) {
        if symbol == '"' {
            close(&mut output, &mut quoted);
            output += "\\\"";
        } else if is_plain(symbol) && quoted.is_empty() {
            output.push(symbol);
        } else {
            quoted.push(symbol);
        }
    }
    close(&mut output, &mut quoted);
    output
}

/// В процентном формате знак процента — часть кода.
fn percent(text: &str) -> String {
    let parts: Vec<String> = text.split('%').map(literal).collect();
    parts.join("%")
}

fn number(part: &Part, node: NodeId) -> String {
    let whole = digits(part, node, "number:min-integer-digits");
    let places = digits(part, node, "number:decimal-places");
    let has_groups = part.flag(node, "number:grouping");
    let factor = part.attribute(node, "number:display-factor");
    if places.is_none() && !has_groups && factor.is_none() && whole.unwrap_or(1) <= 1 {
        return "General".to_owned();
    }
    let whole = whole.unwrap_or(0);
    let mut own: Vec<char> = "0".repeat(whole).chars().collect();
    let inserts: Vec<(usize, String)> = part
        .children(node, "number:embedded-text")
        .filter_map(|text| {
            let place = digits(part, text, "number:position")?;
            Some((place, literal(&part.text(text))))
        })
        .collect();
    let farthest = inserts.iter().map(|(place, _)| place + 1).max();
    let least = if has_groups { 4 } else { 1 };
    while own.len() < least.max(farthest.unwrap_or(0)) {
        own.insert(0, '#');
    }
    let mut output = String::new();
    let total = own.len();
    for (at, symbol) in own.into_iter().enumerate() {
        let left = total - at;
        for (_, text) in inserts.iter().filter(|(place, _)| *place == left) {
            output += text;
        }
        output.push(symbol);
        // Разряды Excel угадывает по одной запятой.
        if has_groups && left == 4 {
            output.push(',');
        }
    }
    for (_, text) in inserts.iter().filter(|(place, _)| *place == 0) {
        output += text;
    }
    let places = places.unwrap_or(0);
    if places > 0 {
        let least = digits(part, node, "number:min-decimal-places");
        // Старые файлы отмечают необязательные знаки пустой заменой.
        let is_loose = part
            .attribute(node, "number:decimal-replacement")
            .is_some_and(|own| own.is_empty());
        let least = least
            .unwrap_or(if is_loose { 0 } else { places })
            .min(places);
        output += &format!(".{}{}", "0".repeat(least), "#".repeat(places - least));
    }
    let factor = factor.and_then(|factor| factor.parse::<f64>().ok());
    let mut factor = factor.unwrap_or(1.0);
    while (1000.0..1e18).contains(&factor) {
        output.push(',');
        factor /= 1000.0;
    }
    output
}

fn scientific(part: &Part, node: NodeId) -> String {
    let get = |name: &str, usual: usize| digits(part, node, name).unwrap_or(usual);
    let places = get("number:decimal-places", 2);
    let share = match places {
        0 => String::new(),
        places => format!(".{}", "0".repeat(places)),
    };
    let whole = "0".repeat(get("number:min-integer-digits", 1).max(1));
    // Порядок, кратный трём, задаётся числом мест перед точкой.
    let lead = match get("number:exponent-interval", 1) {
        interval if interval > whole.len() => "#".repeat(interval - whole.len()),
        _ => String::new(),
    };
    let power = "0".repeat(get("number:min-exponent-digits", 2).max(1));
    format!("{lead}{whole}{share}E+{power}")
}

fn fraction(part: &Part, node: NodeId) -> String {
    let mut output = String::new();
    if let Some(whole) = digits(part, node, "number:min-integer-digits") {
        output = match whole {
            0 => "# ".to_owned(),
            whole => "0".repeat(whole) + " ",
        };
    }
    let top = digits(part, node, "number:min-numerator-digits").unwrap_or(1);
    output += &"?".repeat(top.max(1));
    output.push('/');
    let fixed = part.number(node, "number:denominator-value");
    match fixed.filter(|fixed| (1..=99_999).contains(fixed)) {
        Some(fixed) => output += &fixed.to_string(),
        None => {
            let length = digits(part, node, "number:min-denominator-digits").unwrap_or(1);
            output += &"?".repeat(length.max(1));
        }
    }
    output
}

fn currency(part: &Part, node: NodeId) -> String {
    let symbol = part.text(node);
    // Знаки со своим смыслом внутри скобок записать нельзя.
    if symbol.contains([']', '[', '-', ';']) || symbol.is_empty() {
        return literal(&symbol);
    }
    let language = part.attribute(node, "number:language");
    let country = part.attribute(node, "number:country");
    let number = language.and_then(|own| locale::number(&own, country.as_deref()));
    match number {
        Some(number) => format!("[${symbol}-{number:X}]"),
        None => literal(&symbol),
    }
}
