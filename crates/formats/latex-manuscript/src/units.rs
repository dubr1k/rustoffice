//! Числа и единицы пакета `siunitx`.

use crate::engine::Engine;
use crate::token::{Kind, Token, split, trim};

/// Приставки и единицы: имя команды и знак.
const UNITS: &[(&str, &str)] = &[
    ("pico", "p"),
    ("nano", "n"),
    ("micro", "µ"),
    ("milli", "m"),
    ("centi", "c"),
    ("deci", "d"),
    ("hecto", "h"),
    ("kilo", "k"),
    ("mega", "M"),
    ("giga", "G"),
    ("tera", "T"),
    ("peta", "P"),
    ("femto", "f"),
    ("metre", "m"),
    ("meter", "m"),
    ("gram", "g"),
    ("kilogram", "kg"),
    ("second", "s"),
    ("ampere", "A"),
    ("kelvin", "K"),
    ("mole", "mol"),
    ("candela", "cd"),
    ("hertz", "Hz"),
    ("newton", "N"),
    ("pascal", "Pa"),
    ("joule", "J"),
    ("watt", "W"),
    ("coulomb", "C"),
    ("volt", "V"),
    ("farad", "F"),
    ("ohm", "Ω"),
    ("siemens", "S"),
    ("weber", "Wb"),
    ("tesla", "T"),
    ("henry", "H"),
    ("lumen", "lm"),
    ("lux", "lx"),
    ("becquerel", "Bq"),
    ("gray", "Gy"),
    ("sievert", "Sv"),
    ("katal", "kat"),
    ("radian", "rad"),
    ("steradian", "sr"),
    ("degreeCelsius", "°C"),
    ("celsius", "°C"),
    ("degree", "°"),
    ("arcminute", "′"),
    ("arcsecond", "″"),
    ("minute", "min"),
    ("hour", "h"),
    ("day", "d"),
    ("litre", "l"),
    ("liter", "L"),
    ("tonne", "t"),
    ("hectare", "ha"),
    ("electronvolt", "eV"),
    ("bar", "bar"),
    ("angstrom", "Å"),
    ("dalton", "Da"),
    ("decibel", "dB"),
    ("percent", "%"),
    ("bit", "bit"),
    ("byte", "B"),
    // Готовые сокращения.
    ("nm", "nm"),
    ("um", "µm"),
    ("mm", "mm"),
    ("cm", "cm"),
    ("dm", "dm"),
    ("km", "km"),
    ("m", "m"),
    ("mg", "mg"),
    ("g", "g"),
    ("kg", "kg"),
    ("ns", "ns"),
    ("us", "µs"),
    ("ms", "ms"),
    ("s", "s"),
    ("mol", "mol"),
    ("K", "K"),
    ("A", "A"),
    ("mA", "mA"),
    ("V", "V"),
    ("mV", "mV"),
    ("kV", "kV"),
    ("W", "W"),
    ("kW", "kW"),
    ("MW", "MW"),
    ("J", "J"),
    ("kJ", "kJ"),
    ("N", "N"),
    ("kN", "kN"),
    ("Pa", "Pa"),
    ("kPa", "kPa"),
    ("MPa", "MPa"),
    ("Hz", "Hz"),
    ("kHz", "kHz"),
    ("MHz", "MHz"),
    ("GHz", "GHz"),
    ("eV", "eV"),
    ("keV", "keV"),
    ("MeV", "MeV"),
    ("GeV", "GeV"),
    ("l", "l"),
    ("ml", "ml"),
];

impl Engine<'_> {
    pub(crate) fn unit_command(&mut self, name: &str) -> bool {
        let Some(text) = self.quantity_text(name) else {
            return false;
        };
        self.write(&text);
        true
    }

    /// Число с единицей готовым текстом. `None` — команда не из `siunitx`.
    pub(crate) fn quantity_text(&mut self, name: &str) -> Option<String> {
        let is_known = matches!(
            name,
            "num"
                | "si"
                | "unit"
                | "SI"
                | "qty"
                | "ang"
                | "numrange"
                | "SIrange"
                | "qtyrange"
                | "numlist"
                | "SIlist"
                | "qtylist"
        );
        if !is_known {
            return None;
        }
        self.optional();
        let first = self.required();
        Some(match name {
            "si" | "unit" => self.unit_text(&first),
            "ang" => self.angle(&first),
            "num" => self.number_text(&first),
            "SI" | "qty" => {
                let number = self.number_text(&first);
                // Прежняя запись ставила знак перед числом.
                let before = self.optional().unwrap_or_default();
                let before = self.unit_text(&before);
                let unit = self.required();
                let unit = self.unit_text(&unit);
                format!("{before}{}", with_unit(&number, &unit))
            }
            "numrange" | "SIrange" | "qtyrange" => {
                let second = self.required();
                let (first, second) = (self.number_text(&first), self.number_text(&second));
                let range = format!("{first}–{second}");
                match name {
                    "numrange" => range,
                    _ => {
                        let unit = self.required();
                        with_unit(&range, &self.unit_text(&unit))
                    }
                }
            }
            _ => {
                let all = split(&first, |own| own.kind == Kind::Char(';'));
                let all: Vec<String> = all.iter().map(|own| self.number_text(own)).collect();
                let all = all.join("; ");
                match name {
                    "numlist" => all,
                    _ => {
                        let unit = self.required();
                        with_unit(&all, &self.unit_text(&unit))
                    }
                }
            }
        })
    }

    /// Число: группы по три цифры, десятичный знак языка и порядок.
    fn number_text(&mut self, tokens: &[Token]) -> String {
        let text = self.flat(tokens).replace(' ', "");
        let mark = match self.scope.tongue {
            crate::words::Tongue::English => '.',
            _ => ',',
        };
        number(&text, mark)
    }

    fn unit_text(&mut self, tokens: &[Token]) -> String {
        let mut output = String::new();
        let mut is_under = false;
        let mut is_new = false;
        let mut tokens = trim(tokens).iter().peekable();
        while let Some(token) = tokens.next() {
            let name = match &token.kind {
                Kind::Command(name) => &**name,
                Kind::Char('.' | '\u{A0}') | Kind::Space => {
                    is_new = !output.is_empty();
                    continue;
                }
                Kind::Char('/') => {
                    output.push('/');
                    is_new = false;
                    continue;
                }
                Kind::Char(symbol) => {
                    if std::mem::take(&mut is_new) {
                        output.push('·');
                    }
                    output.push(*symbol);
                    continue;
                }
                Kind::Sup => {
                    let mut power = String::new();
                    while let Some(own) = tokens.next_if(|own| {
                        matches!(own.kind, Kind::Open | Kind::Close)
                            || matches!(own.kind, Kind::Char(one) if one == '-' || one.is_ascii_digit())
                    }) {
                        if let Kind::Char(one) = own.kind {
                            power.push(one);
                        }
                    }
                    output.push_str(&raised(&power));
                    is_new = true;
                    continue;
                }
                _ => continue,
            };
            let argument = |tokens: &mut std::iter::Peekable<std::slice::Iter<'_, Token>>| {
                let mut own = String::new();
                while let Some(token) = tokens.next() {
                    match token.kind {
                        Kind::Char(symbol) => own.push(symbol),
                        Kind::Close => break,
                        _ => {}
                    }
                    if own.len() == 1 && tokens.peek().is_none_or(|next| next.name().is_some()) {
                        break;
                    }
                }
                own
            };
            match name {
                "per" => {
                    is_under = true;
                    is_new = false;
                }
                "squared" => output.push('²'),
                "cubed" => output.push('³'),
                "tothe" | "raiseto" => {
                    let power = argument(&mut tokens);
                    output.push_str(&raised(&power));
                }
                "square" | "cubic" => {
                    // Степень стоит перед единицей, а печатается после неё.
                    let power = if name == "square" { "²" } else { "³" };
                    let mut own = String::new();
                    while let Some(next) = tokens.next_if(|own| own.name().is_some()) {
                        let sign = next.name().and_then(|own| find(own)).unwrap_or_default();
                        own.push_str(sign.0);
                        if !sign.1 {
                            break;
                        }
                    }
                    join(&mut output, &own, &mut is_new, &mut is_under);
                    output.push_str(power);
                    is_new = true;
                }
                "of" => {
                    argument(&mut tokens);
                }
                name => {
                    if let Some((sign, is_prefix)) = find(name) {
                        join(&mut output, sign, &mut is_new, &mut is_under);
                        is_new = !is_prefix;
                    }
                }
            }
        }
        output
    }

    fn angle(&mut self, tokens: &[Token]) -> String {
        let text = self.flat(tokens);
        let parts = text.split(';').zip(["°", "′", "″"]);
        let parts = parts.filter(|(own, _)| !own.trim().is_empty());
        parts
            .map(|(own, sign)| format!("{}{sign}", own.trim()))
            .collect()
    }
}

/// Знак единицы и признак приставки: после неё точка не ставится.
fn find(name: &str) -> Option<(&'static str, bool)> {
    let index = UNITS.iter().position(|(own, _)| *own == name)?;
    Some((UNITS[index].1, index < 13))
}

fn join(output: &mut String, sign: &str, is_new: &mut bool, is_under: &mut bool) {
    if std::mem::take(is_under) {
        output.push('/');
    } else if *is_new && !output.is_empty() {
        output.push('·');
    }
    *is_new = false;
    output.push_str(sign);
}

fn with_unit(number: &str, unit: &str) -> String {
    match (number.is_empty(), unit) {
        (true, unit) => unit.to_owned(),
        (_, "") => number.to_owned(),
        // Градусы, минуты и секунды угла пишут слитно.
        (_, "°" | "′" | "″") => format!("{number}{unit}"),
        _ => format!("{number}\u{A0}{unit}"),
    }
}

fn raised(digits: &str) -> String {
    let raise = |symbol| match symbol {
        '-' => '⁻',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '0' | '4'..='9' => {
            char::from_u32('⁰' as u32 + u32::from(symbol as u8 - b'0')).unwrap_or(symbol)
        }
        symbol => symbol,
    };
    digits.chars().map(raise).collect()
}

fn number(text: &str, mark: char) -> String {
    let (mantissa, power) = match text.split_once(['e', 'E']) {
        Some((mantissa, power)) => (mantissa, Some(power)),
        None => (text, None),
    };
    let mantissa = mantissa.replace("+-", "±").replace("\\pm", "±");
    let mut parts = Vec::new();
    for part in mantissa.split('±') {
        let (whole, rest) = match part.split_once(['.', ',']) {
            Some((whole, rest)) => (whole, Some(rest)),
            None => (part, None),
        };
        let sign = if whole.starts_with('-') { "−" } else { "" };
        let digits: Vec<char> = whole.trim_start_matches(['-', '+']).chars().collect();
        let mut own = sign.to_owned();
        for (index, digit) in digits.iter().enumerate() {
            let left = digits.len() - index;
            if index > 0 && digits.len() > 4 && left.is_multiple_of(3) {
                own.push('\u{202F}');
            }
            own.push(*digit);
        }
        if let Some(rest) = rest {
            own.push(mark);
            own.push_str(rest);
        }
        parts.push(own);
    }
    let mantissa = parts.join("\u{A0}±\u{A0}");
    match power {
        Some(power) if mantissa.is_empty() => format!("10{}", raised(power)),
        Some(power) => format!("{mantissa}\u{A0}·\u{A0}10{}", raised(power)),
        None => mantissa,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_get_groups_and_powers() {
        assert_eq!(number("12345.678", '.'), "12\u{202F}345.678");
        assert_eq!(number("-1234.5", ','), "−1234,5");
        assert_eq!(number("1.5e-10", '.'), "1.5\u{A0}·\u{A0}10⁻¹⁰");
        assert_eq!(number("5+-0.1", '.'), "5\u{A0}±\u{A0}0.1");
    }

    #[test]
    fn units_follow_the_number() {
        assert_eq!(with_unit("5", "°C"), "5\u{A0}°C");
        assert_eq!(with_unit("45", "°"), "45°");
        assert_eq!(find("kilo"), Some(("k", true)));
        assert_eq!(find("metre"), Some(("m", false)));
    }
}
