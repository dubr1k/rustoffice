//! Описание OpenDocument для кода Excel.

use ro_codecs::xml::escape_text;
use ro_odf::attribute;
use ro_odf::units::hex;

use super::code::{Piece, Section, sections};
use super::locale;

/// Элементы стилей для этого кода. Главный называется `name`, разделы — `name`
/// с номером. `None` — у ячейки обычный вид без формата.
pub(crate) fn styles(name: &str, code: &str) -> Option<String> {
    if code.eq_ignore_ascii_case("General") {
        return None;
    }
    let sections = sections(code);
    // Условия раздела по его месту, когда они не названы.
    let usual: &[&str] = match sections.len() {
        0 | 1 => &[],
        2 => &[">=0"],
        3 => &[">0", "<0"],
        _ => &[">0", "<0", "=0"],
    };
    let (last, others) = sections.split_last()?;
    // Язык записан у раздела с датой, а программы берут его у главного стиля.
    let locale = sections.iter().find_map(|section| section.locale);
    let mut output = String::new();
    let mut maps = String::new();
    for (index, section) in others.iter().enumerate() {
        let own = format!("{name}P{index}");
        let Some(condition) = section
            .condition
            .as_deref()
            .or_else(|| usual.get(index).copied())
        else {
            continue;
        };
        output += &style(&own, section, "", (true, locale));
        maps += &format!(
            "<style:map{}{}/>",
            attribute(
                "style:condition",
                &format!("value(){}", condition.replace("<>", "!="))
            ),
            attribute("style:apply-style-name", &own)
        );
    }
    Some(output + &style(name, last, &maps, (false, locale)))
}

fn style(
    name: &str,
    section: &Section,
    maps: &str,
    (is_part, locale): (bool, Option<u32>),
) -> String {
    let pieces = &section.pieces;
    let has = |wanted: fn(&Piece) -> bool| pieces.iter().any(wanted);
    let is_date = section.is_date();
    let has_day = has(|piece| matches!(piece, Piece::Unit('y' | 'm' | 'd', _)));
    let element = if section.is_text() {
        "text-style"
    } else if is_date && has_day {
        "date-style"
    } else if is_date {
        "time-style"
    } else if has(|piece| *piece == Piece::Percent) {
        "percentage-style"
    } else if has(|piece| matches!(piece, Piece::Currency { .. })) {
        "currency-style"
    } else {
        "number-style"
    };
    let mut output = format!("<number:{element}{}", attribute("style:name", name));
    if is_part {
        output += " style:volatile=\"true\"";
    }
    if let Some((language, country)) = section.locale.or(locale).and_then(locale::of_number) {
        output += &attribute("number:language", language);
        output += &attribute("number:country", country);
    }
    if has(|piece| matches!(piece, Piece::Elapsed(..))) {
        output += " number:truncate-on-overflow=\"false\"";
    }
    output.push('>');
    if let Some(color) = section.color {
        output += &format!(
            "<style:text-properties{}/>",
            attribute("fo:color", &hex(color))
        );
    }
    output += &match is_date {
        true => date(pieces),
        false => number(pieces),
    };
    format!("{output}{maps}</number:{element}>")
}

fn text(text: &str) -> String {
    format!("<number:text>{}</number:text>", escape_text(text))
}

fn date(pieces: &[Piece]) -> String {
    let mut output = String::new();
    for (at, piece) in pieces.iter().enumerate() {
        let style = |count: usize| match count {
            0 | 1 => "",
            _ => " number:style=\"long\"",
        };
        output += &match piece {
            Piece::Text(own) => text(own),
            Piece::Unit(unit, count) | Piece::Elapsed(unit, count) => match unit {
                'y' => format!("<number:year{}/>", style(count.saturating_sub(2) + 1)),
                'm' if *count >= 3 => {
                    // Три буквы — краткое название, четыре — полное.
                    let long = style(usize::from(*count != 3) + 1);
                    format!("<number:month number:textual=\"true\"{long}/>")
                }
                'm' => format!("<number:month{}/>", style(*count)),
                'd' if *count >= 3 => {
                    format!("<number:day-of-week{}/>", style(count - 2))
                }
                'd' => format!("<number:day{}/>", style(*count)),
                'h' => format!("<number:hours{}/>", style(*count)),
                'n' => format!("<number:minutes{}/>", style(*count)),
                _ => {
                    let places = match pieces.get(at + 1) {
                        Some(Piece::Fraction(places)) => {
                            format!(" number:decimal-places=\"{places}\"")
                        }
                        _ => String::new(),
                    };
                    format!("<number:seconds{}{places}/>", style(*count))
                }
            },
            Piece::Half => "<number:am-pm/>".to_owned(),
            Piece::Slash => text("/"),
            Piece::Digits(own) => text(own),
            _ => String::new(),
        };
    }
    output
}

fn number(pieces: &[Piece]) -> String {
    let mut output = String::new();
    if pieces.contains(&Piece::Slash) {
        return fraction(pieces);
    }
    let digits: Vec<usize> = (0..pieces.len())
        .filter(|at| matches!(pieces[*at], Piece::Digits(_)))
        .collect();
    let mut at = 0;
    while at < pieces.len() {
        output += &match &pieces[at] {
            Piece::Text(own) => text(own),
            Piece::Percent => text("%"),
            Piece::Currency { symbol, locale } => {
                let known = locale.and_then(locale::of_number);
                let place = known.map(|(language, country)| {
                    attribute("number:language", language) + &attribute("number:country", country)
                });
                format!(
                    "<number:currency-symbol{}>{}</number:currency-symbol>",
                    place.unwrap_or_default(),
                    escape_text(symbol)
                )
            }
            Piece::Own => "<number:text-content/>".to_owned(),
            Piece::General => "<number:number number:min-integer-digits=\"1\"/>".to_owned(),
            Piece::Digits(own) => {
                if let Some(Piece::Exponent(power)) = pieces.get(at + 1) {
                    at += 1;
                    let (whole, share) = own.split_once('.').unwrap_or((own, ""));
                    format!(
                        "<number:scientific-number number:decimal-places=\"{}\" number:min-integer-digits=\"{}\" number:min-exponent-digits=\"{}\"/>",
                        share.len(),
                        zeros(whole).max(1),
                        zeros(power).max(1)
                    )
                } else {
                    // Текст между цифрами одного числа, например в номере
                    // телефона, вставляется внутрь.
                    let last = digits.last().copied().unwrap_or(at);
                    let whole = joined(&pieces[at..=last]);
                    at = last;
                    whole
                }
            }
            _ => String::new(),
        };
        at += 1;
    }
    output
}

fn zeros(text: &str) -> usize {
    text.chars().filter(|symbol| *symbol == '0').count()
}

/// Одно число из кусков цифр и текста между ними.
fn joined(pieces: &[Piece]) -> String {
    let mut whole = String::new();
    let mut inserts: Vec<(usize, &str)> = Vec::new();
    let mut share = None;
    for piece in pieces {
        match piece {
            Piece::Digits(own) => match (&mut share, own.split_once('.')) {
                (None, Some((left, right))) => {
                    whole += left;
                    share = Some(right.to_owned());
                }
                (None, None) => whole += own,
                (Some(share), _) => *share += own,
            },
            // Место считается от последней цифры, поэтому запоминается начало.
            Piece::Text(own) if share.is_none() => inserts.push((count(&whole), own)),
            _ => {}
        }
    }
    let total = count(&whole);
    let share = share.unwrap_or_default();
    // Запятая после последней цифры делит на тысячу, остальные — разряды.
    let tail = if share.is_empty() { &whole } else { &share };
    let thousands = tail
        .chars()
        .rev()
        .take_while(|symbol| *symbol == ',')
        .count();
    let has_groups = whole.trim_end_matches(',').contains(',');
    let places = count(&share);
    let mut output = format!(
        "<number:number number:decimal-places=\"{places}\" number:min-decimal-places=\"{}\" number:min-integer-digits=\"{}\"",
        zeros(&share),
        zeros(&whole)
    );
    if has_groups {
        output += " number:grouping=\"true\"";
    }
    if thousands > 0 {
        let factor = 1000_u64.pow(thousands.min(5) as u32);
        output += &format!(" number:display-factor=\"{factor}\"");
    }
    if inserts.is_empty() {
        return output + "/>";
    }
    output.push('>');
    for (before, text) in inserts {
        output += &format!(
            "<number:embedded-text number:position=\"{}\">{}</number:embedded-text>",
            total - before,
            escape_text(text)
        );
    }
    output + "</number:number>"
}

fn count(text: &str) -> usize {
    text.chars().filter(|symbol| *symbol != ',').count()
}

/// Обыкновенная дробь: `# ??/??` или `0 0/16`.
fn fraction(pieces: &[Piece]) -> String {
    let slash = pieces.iter().position(|piece| *piece == Piece::Slash);
    let (before, after) = pieces.split_at(slash.unwrap_or(0));
    let digits = |pieces: &[Piece]| -> Vec<(usize, String)> {
        let all = pieces.iter().enumerate();
        all.filter_map(|(at, piece)| match piece {
            Piece::Digits(own) => Some((at, own.clone())),
            _ => None,
        })
        .collect()
    };
    let (top, bottom) = (digits(before), digits(after));
    let mut output = String::new();
    let first = top.first().map_or(before.len(), |(at, _)| *at);
    for piece in &before[..first] {
        if let Piece::Text(own) = piece {
            output += &text(own);
        }
    }
    output += "<number:fraction";
    if top.len() > 1 {
        output += &format!(" number:min-integer-digits=\"{}\"", zeros(&top[0].1));
    }
    let numerator = top.last().map_or(1, |(_, own)| own.len());
    output += &format!(" number:min-numerator-digits=\"{numerator}\"");
    // Постоянный знаменатель записан цифрами, а они в коде — обычный текст.
    let own = after.iter().skip(1).map(|piece| match piece {
        Piece::Text(own) | Piece::Digits(own) => own.as_str(),
        _ => "",
    });
    let own: String = own.collect();
    let fixed: String = own.chars().take_while(char::is_ascii_digit).collect();
    match fixed.parse::<u32>().ok().filter(|fixed| *fixed > 0) {
        Some(fixed) => output += &format!(" number:denominator-value=\"{fixed}\"/>"),
        None => {
            let length = bottom.first().map_or(1, |(_, own)| own.len());
            output += &format!(" number:min-denominator-digits=\"{length}\"/>");
        }
    }
    output
}
