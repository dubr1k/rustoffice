//! Сравнение с образцом `Like`.

use super::Order;
use crate::fault::Fault;

enum Piece {
    Any,
    One,
    Digit,
    Letter(char),
    Set(Vec<(char, char)>, bool),
}

pub(super) fn like(text: &str, pattern: &str, order: Order) -> Result<bool, Fault> {
    let fold = |text: &str| match order {
        Order::Binary => text.to_owned(),
        Order::Text => text.to_lowercase(),
    };
    let text: Vec<char> = fold(text).chars().collect();
    let pieces = pieces(&fold(pattern))?;
    let (mut at, mut piece) = (0, 0);
    // Место последней звёздочки: туда возвращаемся, если дальше не сошлось.
    let mut star: Option<(usize, usize)> = None;
    while at < text.len() {
        match pieces.get(piece) {
            Some(Piece::Any) => {
                star = Some((piece, at));
                piece += 1;
            }
            Some(own) if fits(own, text[at]) => {
                piece += 1;
                at += 1;
            }
            _ => {
                let Some((own, from)) = star else {
                    return Ok(false);
                };
                star = Some((own, from + 1));
                piece = own + 1;
                at = from + 1;
            }
        }
    }
    Ok(pieces[piece..].iter().all(|own| matches!(own, Piece::Any)))
}

fn fits(piece: &Piece, letter: char) -> bool {
    match piece {
        Piece::Any | Piece::One => true,
        Piece::Digit => letter.is_ascii_digit(),
        Piece::Letter(own) => *own == letter,
        Piece::Set(ranges, is_not) => {
            let mut own = ranges.iter();
            own.any(|(first, last)| (*first..=*last).contains(&letter)) != *is_not
        }
    }
}

fn pieces(pattern: &str) -> Result<Vec<Piece>, Fault> {
    let mut output = Vec::new();
    let mut letters = pattern.chars().peekable();
    while let Some(letter) = letters.next() {
        output.push(match letter {
            '*' => Piece::Any,
            '?' => Piece::One,
            '#' => Piece::Digit,
            '[' => {
                let mut own = Vec::new();
                loop {
                    match letters.next() {
                        Some(']') => break,
                        Some(letter) => own.push(letter),
                        None => return Err(Fault::ARGUMENT),
                    }
                }
                let is_not = own.first() == Some(&'!');
                let own = &own[usize::from(is_not)..];
                // Пустые скобки ничего не значат.
                if own.is_empty() && !is_not {
                    continue;
                }
                Piece::Set(ranges(own)?, is_not)
            }
            letter => Piece::Letter(letter),
        });
    }
    Ok(output)
}

fn ranges(mut own: &[char]) -> Result<Vec<(char, char)>, Fault> {
    let mut output = Vec::new();
    loop {
        own = match *own {
            [] => return Ok(output),
            [first, '-', last, ..] => {
                if first > last {
                    return Err(Fault::ARGUMENT);
                }
                output.push((first, last));
                &own[3..]
            }
            [first, ..] => {
                output.push((first, first));
                &own[1..]
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_like_in_the_reference() {
        let own = |text, pattern| like(text, pattern, Order::Binary).unwrap();
        assert!(own("aBBBa", "a*a"));
        assert!(own("F", "[A-Z]"));
        assert!(!own("F", "[!A-Z]"));
        assert!(own("a2a", "a#a"));
        assert!(own("aM5b", "a[L-P]#[!c-e]"));
        assert!(own("BAT123khg", "B?T*"));
        assert!(!own("CAT123khg", "B?T*"));
        assert!(own("ab", "a*b*") && own("a*b", "a[*]b") && !own("", "?"));
        assert!(like("АБВ", "абв", Order::Text).unwrap());
        assert!(like("a", "[a", Order::Binary).is_err());
    }
}
