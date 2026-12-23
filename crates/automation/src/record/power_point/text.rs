//! Отличия текста фигуры или ячейки.

use ro_slides::{Align, Bullet, Count, LevelStyle, Spacing, TextParagraph, TextStyle};

use super::super::script::{difference, literal, pieces, stretches};
use super::rounded;
use super::shape::{color, state};

/// Знак вместе с оформлением: прямым и видимым. Конец абзаца его не имеет.
struct Letter<'a> {
    own: Option<(&'a TextStyle, TextStyle)>,
}

fn level(levels: &[LevelStyle], own: &TextParagraph) -> LevelStyle {
    let at = usize::from(own.level).min(levels.len().saturating_sub(1));
    levels.get(at).cloned().unwrap_or_default()
}

fn text_of(lines: &[TextParagraph]) -> Vec<char> {
    let lines: Vec<String> = lines.iter().map(TextParagraph::text).collect();
    lines.join("\r").chars().collect()
}

fn letters<'a>(lines: &'a [TextParagraph], levels: &[LevelStyle]) -> Vec<Letter<'a>> {
    let mut output = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if at > 0 {
            output.push(Letter { own: None });
        }
        let base = level(levels, line).style;
        for run in &line.runs {
            let shown = run.style.over(&base);
            let own = run.text.chars().map(|_| Letter {
                own: Some((&run.style, shown.clone())),
            });
            output.extend(own);
        }
    }
    output
}

/// Дописывает строки, которые делают из прежнего текста новый. `None` — есть
/// отличие, которого код не выразит.
pub(super) fn changes(
    target: &str,
    (was, now): (&[TextParagraph], &[TextParagraph]),
    levels: &[LevelStyle],
    output: &mut Vec<String>,
) -> Option<()> {
    if was == now {
        return Some(());
    }
    // Поле и ссылку правка текста не создаёт.
    let special = |lines: &[TextParagraph]| -> Vec<_> {
        let runs = lines.iter().flat_map(|own| &own.runs);
        let runs = runs.filter(|own| own.locked || own.is_number || own.link.is_some());
        runs.map(|own| (own.text.clone(), own.link.clone()))
            .collect()
    };
    if special(was) != special(now) {
        return None;
    }
    let (old, new) = (text_of(was), text_of(now));
    let edit = difference(&old, &new, usize::MAX);
    if let Some((start, gone, range)) = edit.clone() {
        write(target, (&old, &new), (start, gone, range), output);
    }
    let (start, gone, range) = edit.unwrap_or((new.len(), 0, new.len()..new.len()));
    let (before, after) = (letters(was, levels), letters(now, levels));
    // Новый текст получает оформление знака перед ним, первый — знака за ним.
    let typed = start.checked_sub(1).or(Some(start));
    let typed = typed.and_then(|own| before.get(own)?.own.as_ref());
    let usual = level(levels, now.first()?).style;
    let direct = TextStyle::default();
    let mut lines = Vec::with_capacity(after.len());
    for (at, letter) in after.iter().enumerate() {
        let Some((own, shown)) = &letter.own else {
            lines.push(Vec::new());
            continue;
        };
        let (old, seen) = if range.contains(&at) {
            typed.map_or((&direct, &usual), |(own, seen)| (*own, seen))
        } else {
            let at = if at < start {
                at
            } else {
                at - range.len() + gone
            };
            before
                .get(at)?
                .own
                .as_ref()
                .map(|(own, seen)| (*own, seen))?
        };
        lines.push(match old == *own {
            true => Vec::new(),
            false => font((old, seen), (own, shown))?,
        });
    }
    for (place, own) in stretches(lines.into_iter()) {
        let part = match place == (0..after.len()) {
            true => target.to_owned(),
            false => format!("{target}.Characters({}, {})", place.start + 1, place.len()),
        };
        output.extend(own.into_iter().map(|own| format!("{part}{own}")));
    }
    if was.len() == now.len() {
        let lines: Option<Vec<Vec<String>>> = was
            .iter()
            .zip(now)
            .map(|(was, now)| paragraph((was, now), &level(levels, now)))
            .collect();
        for (place, own) in stretches(lines?.into_iter()) {
            let part = match place == (0..now.len()) {
                true => target.to_owned(),
                false => format!("{target}.Paragraphs({}, {})", place.start + 1, place.len()),
            };
            output.extend(own.into_iter().map(|own| format!("{part}{own}")));
        }
    }
    Some(())
}

fn write(
    target: &str,
    (old, new): (&[char], &[char]),
    (start, gone, range): (usize, usize, std::ops::Range<usize>),
    output: &mut Vec<String>,
) {
    let text: String = new[range].iter().collect();
    let parts = pieces(&text);
    let is_all = gone == old.len();
    let is_end = start == old.len();
    let place = match (is_all, is_end) {
        (true, _) | (_, true) => target.to_owned(),
        _ => format!("{target}.Characters({}, {gone})", start + 1),
    };
    let Some((first, rest)) = parts.split_first() else {
        output.push(match is_all {
            true => format!("{place}.Text = \"\""),
            false => format!("{place}.Delete"),
        });
        return;
    };
    let member = match is_all || gone > 0 {
        true => ".Text =",
        false => ".InsertAfter",
    };
    output.push(format!("{place}{member} {}", literal(first)));
    let mut at = start + first.chars().count();
    for part in rest {
        let place = match is_all || is_end {
            true => target.to_owned(),
            false => format!("{target}.Characters({}, 0)", at + 1),
        };
        output.push(format!("{place}.InsertAfter {}", literal(part)));
        at += part.chars().count();
    }
}

/// Оформление знаков: прямое и видимое, прежнее и новое.
fn font(
    (was, _): (&TextStyle, &TextStyle),
    (now, shown): (&TextStyle, &TextStyle),
) -> Option<Vec<String>> {
    if was.strike != now.strike || was.caps != now.caps {
        return None;
    }
    let mut output = Vec::new();
    for (name, old, new, own) in [
        ("Bold", was.bold, now.bold, shown.bold),
        ("Italic", was.italic, now.italic, shown.italic),
        ("Underline", was.underline, now.underline, shown.underline),
    ] {
        if old != new {
            output.push(format!(".Font.{name} = {}", state(own.unwrap_or(false))));
        }
    }
    if was.centipoints != now.centipoints {
        let own = f64::from(shown.centipoints?) / 100.0;
        output.push(format!(".Font.Size = {}", rounded(own)));
    }
    if was.font != now.font {
        let own = literal(shown.font.as_ref()?);
        output.push(format!(".Font.Name = {own}"));
    }
    if was.baseline != now.baseline {
        let own = f64::from(shown.baseline.unwrap_or(0)) / 100_000.0;
        output.push(format!(".Font.BaselineOffset = {}", rounded(own)));
    }
    if was.color != now.color {
        output.extend(color(".Font.Color", shown.color.as_ref()?)?);
    }
    Some(output)
}

fn paragraph(
    (was, now): (&TextParagraph, &TextParagraph),
    level: &LevelStyle,
) -> Option<Vec<String>> {
    if was.marker != now.marker || was.margin != now.margin || was.indent != now.indent {
        return None;
    }
    let mut output = Vec::new();
    if was.level != now.level {
        output.push(format!(".IndentLevel = {}", now.level + 1));
    }
    if was.align != now.align {
        let own = match now.align.unwrap_or(level.align) {
            Align::Start => "ppAlignLeft",
            Align::Center => "ppAlignCenter",
            Align::End => "ppAlignRight",
            Align::Justify => "ppAlignJustify",
        };
        output.push(format!(".ParagraphFormat.Alignment = {own}"));
    }
    if was.bullet != now.bullet {
        let own = now.bullet.as_ref().unwrap_or(&level.bullet);
        let line = match own {
            None => ".Visible = msoFalse".to_owned(),
            Some(Bullet::Text(own)) => {
                let mut letters = own.chars();
                let (Some(letter), None) = (letters.next(), letters.next()) else {
                    return None;
                };
                format!(".Character = {}", u32::from(letter))
            }
            Some(Bullet::Number(own)) if *own == Count::from("%.") => {
                ".Type = ppBulletNumbered".to_owned()
            }
            Some(Bullet::Number(_)) => return None,
        };
        output.push(format!(".ParagraphFormat.Bullet{line}"));
    }
    for (name, old, new, usual) in [
        ("Within", &was.line, &now.line, &level.line),
        ("Before", &was.before, &now.before, &level.before),
        ("After", &was.after, &now.after, &level.after),
    ] {
        if old == new {
            continue;
        }
        let (rule, own) = match new.as_ref().or(usual.as_ref())? {
            Spacing::Percent(own) => (true, f64::from(*own) / 100_000.0),
            Spacing::Exact(own) => (false, f64::from(*own) / 100.0),
        };
        let format = ".ParagraphFormat";
        output.push(format!("{format}.LineRule{name} = {}", state(rule)));
        output.push(format!("{format}.Space{name} = {}", rounded(own)));
    }
    Some(output)
}
