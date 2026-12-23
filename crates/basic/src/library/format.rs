//! `Format`: числа, даты и строки по образцу.
//!
//! Числовые образцы VBA записываются так же, как у ячеек, и разбирает их движок
//! формул. У дат запись своя: `n` — минуты, `ww` — неделя, `y` — день года.

use ro_calc::format::FormatCode;
use ro_i18n::Language;

use super::Arguments;
use super::dates::{self, Week, day_name, month_name};
use crate::Locale;
use crate::fault::Fault;
use crate::value::date::Moment;
use crate::value::{Order, Rules, Value};

pub(super) fn format(
    value: &Value,
    code: &str,
    locale: Locale,
    week: Week,
) -> Result<Value, Fault> {
    if code.is_empty() {
        return match value {
            Value::Null => Ok(Value::from("")),
            value => value.to_text(locale).map(Value::Text),
        };
    }
    let name = code.to_lowercase();
    if let Value::Null | Value::Empty = value {
        // У образца для чисел четвёртая часть отвечает за пустое.
        if matches!(value, Value::Null) {
            let part = code.split(';').nth(3).unwrap_or_default();
            return Ok(Value::text(part.replace('"', "")));
        }
    }
    let number = value.number_in(locale);
    let date = || value.to_date(locale).ok();
    let russian = locale.language == Language::Russian;
    let code = match name.as_str() {
        "general number" => return value.to_text(locale).map(Value::Text),
        "currency" if russian => "#,##0.00 ₽",
        "currency" => "$#,##0.00;($#,##0.00)",
        "fixed" => "0.00",
        "standard" => "#,##0.00",
        "percent" => "0.00%",
        "scientific" => "0.00E+00",
        "yes/no" | "true/false" | "on/off" => {
            let is_true = number? != 0.0;
            let pick =
                |own: [&'static str; 4]| own[usize::from(!russian) * 2 + usize::from(!is_true)];
            return Ok(Value::from(match name.as_str() {
                "yes/no" => pick(["Да", "Нет", "Yes", "No"]),
                "true/false" => pick(["Истина", "Ложь", "True", "False"]),
                _ => pick(["Вкл", "Выкл", "On", "Off"]),
            }));
        }
        "general date" => {
            let own = Value::Date(date().ok_or(Fault::TYPE)?);
            return own.to_text(locale).map(Value::Text);
        }
        "long date" if russian => "d mmmm yyyy \"г.\"",
        "long date" => "dddd, mmmm d, yyyy",
        "medium date" => "dd-mmm-yy",
        "short date" if russian => "dd.mm.yyyy",
        "short date" => "m/d/yyyy",
        "long time" if russian => "h:nn:ss",
        "long time" => "h:nn:ss AM/PM",
        "medium time" => "hh:nn AM/PM",
        "short time" => "hh:nn",
        _ => code,
    };
    if is_date(code) && !matches!(value, Value::Text(_) if date().is_none()) {
        let own = date().and_then(Moment::of).ok_or(Fault::TYPE)?;
        return Ok(Value::text(date_text(own, code, locale, week)));
    }
    let is_text = code.contains(['@', '&', '<', '>', '!']);
    match (number, value) {
        (Ok(number), _) if !is_text => {
            let own = ro_calc::Value::number(number);
            let code = FormatCode::parse(code, Language::English);
            Ok(Value::text(code.render(&own, locale.language, false).text))
        }
        _ if is_text => Ok(Value::text(text(&value.to_text(locale)?, code))),
        // Текст под числовым образцом остаётся как есть.
        _ => value.to_text(locale).map(Value::Text),
    }
}

/// Что показывает `FormatNumber` и похожие функции.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Number,
    Currency,
    Percent,
}

/// Число с заданными знаками после запятой, скобками и разрядами.
pub(super) fn number(rules: Rules, own: &[Value], look: Look) -> Result<Value, Fault> {
    let own = Arguments::new(rules, own);
    let value = Value::Double(own.number(0)?);
    let digits = match own.long_or(1, -1)? {
        -1 => 2,
        digits => usize::try_from(digits).map_err(|_| Fault::ARGUMENT)?,
    };
    if digits > 255 {
        return Err(Fault::ARGUMENT);
    }
    let is_russian = rules.locale.language == Language::Russian;
    // Минус два — как принято в системе.
    let flag = |at: usize, usual: bool| {
        Ok(match own.long_or(at, -2)? {
            -2 => usual,
            own => own != 0,
        })
    };
    let has_zero = flag(2, true)?;
    let has_parens = flag(3, look == Look::Currency && !is_russian)?;
    let mut code = String::from(if flag(4, true)? { "#,##" } else { "" });
    code.push(if has_zero { '0' } else { '#' });
    if digits > 0 {
        code.push('.');
        code.push_str(&"0".repeat(digits));
    }
    let code = match look {
        Look::Number => code,
        Look::Percent => code + "%",
        Look::Currency if is_russian => code + " ₽",
        Look::Currency => format!("${code}"),
    };
    let code = match has_parens {
        true => format!("{code};({code})"),
        false => code,
    };
    format(&value, &code, rules.locale, Week::default())
}

/// Дата в одном из пяти видов.
pub(super) fn moment(rules: Rules, own: &[Value]) -> Result<Value, Fault> {
    let own = Arguments::new(rules, own);
    let code = match own.long_or(1, 0)? {
        0 => "general date",
        1 => "long date",
        2 => "short date",
        3 => "long time",
        4 => "short time",
        _ => return Err(Fault::ARGUMENT),
    };
    format(own.value(0)?, code, rules.locale, Week::default())
}

/// Части образца без кавычек и косых черт.
enum Piece {
    Letters(String),
    Literal(String),
}

fn pieces(code: &str) -> Vec<Piece> {
    let mut output = Vec::new();
    let mut letters = code.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => {
                let own = letters.by_ref().take_while(|own| *own != '"');
                output.push(Piece::Literal(own.collect()));
            }
            '\\' => output.push(Piece::Literal(letters.next().into_iter().collect())),
            _ if letter.is_ascii_alphabetic() => {
                let mut own = letter.to_ascii_lowercase().to_string();
                let is_same = |next: &char| next.to_ascii_lowercase() == own.as_bytes()[0] as char;
                let mut count = 1;
                while letters.next_if(is_same).is_some() {
                    count += 1;
                }
                own = own.repeat(count);
                output.push(Piece::Letters(own));
            }
            _ => output.push(Piece::Literal(letter.to_string())),
        }
    }
    output
}

fn is_date(code: &str) -> bool {
    let mut has_date = false;
    for piece in pieces(code) {
        match piece {
            Piece::Letters(own) => {
                has_date |= own.starts_with(['d', 'm', 'y', 'h', 'n', 's', 'q', 'w'])
            }
            // Знаки чисел перевешивают.
            Piece::Literal(own) if own == "0" || own == "#" => return false,
            Piece::Literal(_) => {}
        }
    }
    has_date
}

fn date_text(own: Moment, code: &str, locale: Locale, week: Week) -> String {
    let rules = Rules {
        locale,
        order: Order::Binary,
    };
    let lower = code.to_lowercase();
    let is_half = ["am/pm", "a/p", "ampm"]
        .iter()
        .any(|mark| lower.contains(mark));
    let hour = match is_half {
        true => (own.hour + 11) % 12 + 1,
        false => own.hour,
    };
    let has_day = lower.contains('d');
    let mut output = String::new();
    // После часов `m` значит минуты.
    let mut after_hour = false;
    let pieces = pieces(code);
    let mut at = 0;
    while at < pieces.len() {
        let letters = match &pieces[at] {
            Piece::Literal(own) => {
                output.push_str(own);
                at += 1;
                continue;
            }
            Piece::Letters(own) => own.as_str(),
        };
        let two = |value: i64| match letters.len() {
            1 => value.to_string(),
            _ => format!("{value:02}"),
        };
        // AM/PM приходит кусками `a`, `m`, `/`, `p`, `m`.
        if letters == "a" {
            let size = match (pieces.get(at + 1), pieces.get(at + 2)) {
                (Some(Piece::Letters(own)), _) if own == "m" => 5,
                (_, Some(Piece::Letters(own))) if own == "p" => 3,
                _ => 0,
            };
            if size > 0 {
                let is_morning = own.hour < 12;
                output.push_str(match (size, is_morning) {
                    (5, true) => "AM",
                    (5, false) => "PM",
                    (_, true) => "A",
                    (_, false) => "P",
                });
                at += size;
                continue;
            }
        }
        let weekday = (own.weekday() - 1) as usize;
        let month = (own.month - 1) as usize;
        let text = match letters {
            "d" | "dd" => two(own.day),
            "ddd" => day_name(weekday, true, rules),
            "dddd" => day_name(weekday, false, rules),
            "ddddd" => date_text(
                own,
                if locale.is_american() {
                    "m/d/yyyy"
                } else {
                    "dd.mm.yyyy"
                },
                locale,
                week,
            ),
            "w" => week.day(own).to_string(),
            "ww" => week.number(own).unwrap_or_default().to_string(),
            "m" | "mm" if after_hour => two(own.minute),
            "m" | "mm" => two(own.month),
            "mmm" => month_name(month, true, rules)
                .unwrap_or_default()
                .to_lowercase_in(locale),
            "mmmm" => match has_day {
                true => genitive(month, rules),
                false => month_name(month, false, rules).unwrap_or_default(),
            },
            "q" => ((own.month - 1) / 3 + 1).to_string(),
            "y" => dates::day_of_year(own).unwrap_or_default().to_string(),
            "yy" => format!("{:02}", own.year % 100),
            "yyyy" => own.year.to_string(),
            "h" | "hh" => two(hour),
            "n" | "nn" => two(own.minute),
            "s" | "ss" => two(own.second),
            "ttttt" => date_text(
                own,
                if locale.is_american() {
                    "h:nn:ss am/pm"
                } else {
                    "h:nn:ss"
                },
                locale,
                week,
            ),
            other => other.to_owned(),
        };
        after_hour = letters.starts_with('h');
        output.push_str(&text);
        at += 1;
    }
    output
}

trait LowercaseIn {
    fn to_lowercase_in(self, locale: Locale) -> String;
}

impl LowercaseIn for String {
    /// Русские сокращения месяцев пишутся со строчной буквы.
    fn to_lowercase_in(self, locale: Locale) -> String {
        match locale.language {
            Language::Russian => self.to_lowercase(),
            Language::English => self,
        }
    }
}

/// «22 декабря», а не «22 Декабрь».
fn genitive(month: usize, rules: Rules) -> String {
    let name = month_name(month, false, rules).unwrap_or_default();
    if rules.locale.language == Language::English {
        return name;
    }
    let name = name.to_lowercase();
    match name.strip_suffix(['ь', 'й']) {
        Some(stem) => format!("{stem}я"),
        None => name + "а",
    }
}

/// Строка по образцу: `@` — знак или пробел, `&` — знак или ничего.
fn text(own: &str, code: &str) -> String {
    let own = match code.contains('<') {
        true => own.to_lowercase(),
        false if code.contains('>') => own.to_uppercase(),
        false => own.to_owned(),
    };
    let is_left = code.contains('!');
    let places = code.chars().filter(|own| matches!(own, '@' | '&')).count();
    let mut letters: std::collections::VecDeque<char> = own.chars().collect();
    let mut skipped = match is_left {
        true => 0,
        false => places.saturating_sub(letters.len()),
    };
    let mut left = places;
    let mut output = String::new();
    for piece in pieces(code) {
        let literal = match piece {
            Piece::Letters(own) | Piece::Literal(own) => own,
        };
        match literal.as_str() {
            "@" | "&" => {
                left -= 1;
                if skipped > 0 {
                    skipped -= 1;
                    if literal == "@" {
                        output.push(' ');
                    }
                    continue;
                }
                match letters.pop_front() {
                    Some(letter) => output.push(letter),
                    None if literal == "@" => output.push(' '),
                    None => {}
                }
                // Лишние знаки уходят на последнее место.
                if left == 0 {
                    output.extend(letters.drain(..));
                }
            }
            "<" | ">" | "!" => {}
            own => output.push_str(own),
        }
    }
    output.extend(letters);
    output
}
