//! Слияние двух вариантов одного абзаца.

use std::ops::Range;

use ro_session::{Order, merged_value, splice};

use crate::{TextParagraph, TextRun};

/// Знак вместе с оформлением его части. Текст части при этом не важен.
#[derive(Clone, PartialEq)]
struct Letter {
    symbol: char,
    look: TextRun,
}

fn letters(paragraph: &TextParagraph) -> Vec<Letter> {
    let runs = paragraph.runs.iter().flat_map(|run| {
        let look = TextRun {
            text: String::new(),
            ..run.clone()
        };
        run.text.chars().map(move |symbol| Letter {
            symbol,
            look: look.clone(),
        })
    });
    runs.collect()
}

/// Что в тексте заменили: участок прежнего и длина нового.
fn change<T: PartialEq>(old: &[T], new: &[T]) -> (Range<usize>, usize) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let rest = old[start..].iter().rev().zip(new[start..].iter().rev());
    let end = rest.take_while(|(a, b)| a == b).count();
    (start..old.len() - end, new.len() - end - start)
}

/// Место курсора после замены текста целиком, в байтах.
pub(super) fn follow(old: &str, new: &str, offset: usize) -> usize {
    let (before, after): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (range, len) = change(&before, &after);
    let at = old
        .get(..offset)
        .map_or(before.len(), |own| own.chars().count());
    let at = if at <= range.start {
        at
    } else if at >= range.end {
        at - range.end + range.start + len
    } else {
        range.start + len
    };
    after[..at.min(after.len())]
        .iter()
        .map(|own| own.len_utf8())
        .sum()
}

/// Место знака исходного текста в новом. `None` — его заменили.
fn kept(index: usize, (range, len): &(Range<usize>, usize)) -> Option<usize> {
    match index {
        index if index < range.start => Some(index),
        index if index >= range.end => Some(index - range.end + range.start + len),
        _ => None,
    }
}

pub(super) fn both(
    base: &TextParagraph,
    own: &TextParagraph,
    other: &TextParagraph,
    order: Order,
) -> (TextParagraph, bool) {
    let mut has_clash = false;
    let runs = match own.runs == base.runs {
        true => other.runs.clone(),
        false if other.runs == base.runs => own.runs.clone(),
        false => {
            let (runs, clash) = both_runs(base, own, other, order);
            has_clash |= clash;
            runs
        }
    };
    macro_rules! pick {
        ($($name:ident),*) => {
            TextParagraph {
                runs,
                $($name: {
                    let (value, clash) = merged_value(&base.$name, &own.$name, &other.$name);
                    has_clash |= clash;
                    value
                },)*
            }
        };
    }
    let paragraph = pick!(
        level, align, bullet, marker, line, before, after, margin, indent, tabs, origin
    );
    (paragraph, has_clash)
}

fn both_runs(
    base: &TextParagraph,
    own: &TextParagraph,
    other: &TextParagraph,
    order: Order,
) -> (Vec<TextRun>, bool) {
    let mut has_clash = false;
    let (old, mine, mut output) = (letters(base), letters(own), letters(other));
    let symbols = |all: &[Letter]| all.iter().map(|own| own.symbol).collect::<Vec<_>>();
    let my_change = change(&symbols(&old), &symbols(&mine));
    let their_change = change(&symbols(&old), &symbols(&output));
    for (index, was) in old.iter().enumerate() {
        let places = (kept(index, &my_change), kept(index, &their_change));
        if let (Some(at), Some(place)) = places {
            let theirs = &output[place].look;
            let (look, clash) = merged_value(&was.look, &mine[at].look, theirs);
            has_clash |= clash;
            output[place].look = look;
        }
    }
    let (range, len) = my_change;
    let text = &mine[range.start..range.start + len];
    if len > 0 || !range.is_empty() {
        for (range, has_text) in splice(&range, len, &their_change.0, their_change.1, order) {
            let with = if has_text { text } else { &[] };
            output.splice(range, with.iter().cloned());
        }
    }
    let mut runs: Vec<TextRun> = Vec::new();
    for Letter { symbol, look } in output {
        let is_same = |last: &TextRun| {
            TextRun {
                text: String::new(),
                ..last.clone()
            } == look
        };
        match runs.last_mut().filter(|last| is_same(last)) {
            Some(last) => last.text.push(symbol),
            None => runs.push(TextRun {
                text: symbol.into(),
                ..look
            }),
        }
    }
    if runs.is_empty() {
        // Оформление пустого абзаца держит его пустая часть.
        let empty = own.runs.iter().chain(&other.runs).take(1).cloned();
        runs = empty.collect();
        runs.iter_mut().for_each(|run| run.text.clear());
    }
    (runs, has_clash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_both_sides_stay() {
        let plain = TextParagraph::plain;
        let base = plain("Hello world");
        let (all, has_clash) = both(
            &base,
            &plain("Hello big world"),
            &plain("Hello world!"),
            Order::Second,
        );
        assert_eq!(
            (all.text().as_str(), has_clash),
            ("Hello big world!", false)
        );
        assert_eq!(follow("Hello world", "Hello big world", 11), 15);
        assert_eq!(follow("Привет", "Ну, Привет", 4), 10);
    }
}
