//! Текст слайдов.

use ro_slides::shapes::Color;
use ro_slides::{
    Align, Bullet, Caps, Count, Digits, LINE_BREAK, Link, Marker, Spacing, TextParagraph, TextRun,
    TextStyle,
};

use super::link;
use crate::file::File;
use crate::lost::Loss;
use crate::paint::{Keeper, emu};
use crate::text::{self, Label, Leading, Letters, Line, Paragraph, Piece};

/// Уровней текста у PowerPoint девять.
const MAX_LEVEL: usize = 8;

pub fn style(own: &Letters) -> TextStyle {
    TextStyle {
        bold: own.bold,
        italic: own.italic,
        underline: own.underline.map(|own| own != text::Underline::None),
        centipoints: own
            .size
            .map(|own| (own.clamp(1.0, 4000.0) * 100.0).round() as u32),
        strike: own.strike,
        baseline: own.script.map(|own| match own {
            text::Script::Normal => 0,
            text::Script::Above => 30_000,
            text::Script::Below => -25_000,
        }),
        color: own.color.map(|own| own.color(1.0)),
        font: own.font.clone(),
        caps: own.caps.map(|own| match own {
            text::Caps::None => Caps::None,
            text::Caps::All => Caps::All,
            text::Caps::Small => Caps::Small,
        }),
    }
}

/// Недостающее договаривается прямо: у пустого образца свои умолчания.
fn full(own: Letters) -> TextStyle {
    let usual = Letters {
        size: Some(12.0),
        bold: Some(false),
        italic: Some(false),
        underline: Some(text::Underline::None),
        ..Letters::default()
    };
    let style = style(&own.over(usual));
    TextStyle {
        color: style.color.or_else(|| Some(Color::rgb([0; 3]))),
        ..style
    }
}

pub fn align(own: Option<text::Align>) -> Align {
    match own {
        Some(text::Align::Center) => Align::Center,
        Some(text::Align::Right) => Align::End,
        Some(text::Align::Justify) => Align::Justify,
        _ => Align::Start,
    }
}

fn leading(own: Leading) -> Spacing {
    match own {
        Leading::Times(own) => Spacing::Percent((own.clamp(0.1, 10.0) * 100_000.0).round() as u32),
        // «Не меньше» у слайдов нет, ближе всего точная высота.
        Leading::AtLeast(own) | Leading::Exactly(own) => {
            Spacing::Exact((own.clamp(1.0, 1500.0) * 100.0).round() as u32)
        }
    }
}

fn space(own: Option<f64>) -> Spacing {
    let own = own.unwrap_or(0.0).clamp(0.0, 1500.0);
    Spacing::Exact((own * 100.0).round() as u32)
}

/// Абзацы текста. `base` — оформление, которое действует под стилем абзаца,
/// `number` — номер слайда.
pub fn paragraphs(
    file: &File,
    lines: &[Line],
    base: &Letters,
    number: u32,
    keeper: &mut dyn Keeper,
) -> Vec<TextParagraph> {
    let mut output = Vec::with_capacity(lines.len());
    for line in lines {
        let own = Paragraph::of(&line.style);
        let letters = Letters::of(&line.style).over(base.clone());
        let mut runs: Vec<TextRun> = Vec::new();
        for run in &line.runs {
            let is_number = run.piece == Piece::PageNumber;
            let text = match &run.piece {
                Piece::Text(text) => text.clone(),
                Piece::Line | Piece::Column | Piece::Page => LINE_BREAK.to_string(),
                Piece::PageNumber => number.to_string(),
                Piece::PageCount => continue,
                Piece::Object(_) => {
                    keeper.lose(Loss::Objects);
                    continue;
                }
                Piece::Note(_) => continue,
            };
            let target = run.link.as_deref().and_then(|own| link(own, keeper));
            runs.push(TextRun {
                text,
                style: full(run.letters.clone().over(letters.clone())),
                is_number,
                locked: is_number,
                link: target,
                ..TextRun::default()
            });
        }
        if runs.is_empty() {
            // Пустой абзац тоже держит высоту своим кеглем.
            runs.push(TextRun {
                style: full(letters.clone()),
                ..TextRun::default()
            });
        }
        let mut paragraph = TextParagraph {
            runs,
            align: Some(align(own.align)),
            bullet: Some(None),
            line: own.leading.map(leading),
            before: Some(space(own.before)),
            after: Some(space(own.after)),
            ..TextParagraph::default()
        };
        let left = own.left.unwrap_or(0.0);
        let mut margin = left;
        let mut indent = own.first.map_or(0.0, |own| own - left);
        if let Some((id, level)) = line.list {
            paragraph.level = level.min(MAX_LEVEL) as u8;
            let levels = text::levels(file, id);
            if let Some(own) = levels.get(level) {
                paragraph.bullet = Some(bullet(&own.label));
                paragraph.marker = Marker::default();
                margin = own.indent + own.text_indent;
                indent = -own.text_indent;
            }
        }
        // Текст не выходит за левый край рамки.
        let margin = margin.clamp(0.0, 4000.0);
        paragraph.margin = Some(emu(margin));
        paragraph.indent = Some(emu(indent.clamp(-margin, 4000.0)));
        output.push(paragraph);
    }
    output
}

fn bullet(own: &Label) -> Option<Bullet> {
    match own {
        Label::None => None,
        Label::Text(own) => Some(Bullet::Text(own.chars().take(4).collect())),
        Label::Number(own, before, after) => Some(Bullet::Number(Count {
            digits: match own {
                text::Digits::Decimal => Digits::Arabic,
                text::Digits::UpperRoman => Digits::Roman,
                text::Digits::LowerRoman => Digits::SmallRoman,
                text::Digits::UpperLetter => Digits::Letters,
                text::Digits::LowerLetter => Digits::SmallLetters,
            },
            ..Count::from(format!("{before}%{after}").as_str())
        })),
    }
}

/// Простой текст заметок.
pub fn notes(lines: &[Line]) -> String {
    text::plain(lines).trim_end().to_owned()
}

/// Адрес ссылки объекта или текста.
pub fn target(own: &str) -> Option<Link> {
    let lower = own.to_lowercase();
    let is_web = ["http://", "https://", "mailto:"]
        .iter()
        .any(|start| lower.starts_with(start));
    if is_web {
        return Some(Link::Address(own.to_owned()));
    }
    // Внутренние переходы Keynote записаны как `?slide=+1`.
    match lower.rsplit_once("slide=")?.1 {
        "+1" | "next" => Some(Link::Next),
        "-1" | "previous" => Some(Link::Previous),
        "first" => Some(Link::First),
        "last" => Some(Link::Last),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lead_to_pages_and_slides() {
        assert_eq!(target("?slide=+1"), Some(Link::Next));
        let web = "https://example.org/";
        assert_eq!(target(web), Some(Link::Address(web.to_owned())));
        assert_eq!(target("file:///tmp/a"), None);
    }
}
