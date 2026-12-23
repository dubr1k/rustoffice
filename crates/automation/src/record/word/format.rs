//! Отличия оформления знаков и абзацев.

use std::ops::Range;

use ro_writer::{
    Alignment, Document, LineSpacing, ListMark, Paragraph, ParagraphFormat, TextFormat,
};

use super::super::script::{literal, number, rgb, stretches, truth};
use super::{Step, twips};
use crate::word::locate;

/// Отрезок текста и строки, которые меняют его оформление.
pub(super) struct Region {
    pub start: usize,
    pub end: usize,
    pub lines: Vec<String>,
}

impl Region {
    /// Лежит ли выделение внутри этих абзацев, касаясь первого и последнего.
    pub fn touches(&self, document: &Document, (start, end): (usize, usize)) -> bool {
        let same = |one: usize, two: usize| {
            locate(document, one).paragraph == locate(document, two).paragraph
        };
        same(start, self.start) && same(end, self.end)
    }
}

/// Всё, что в шаге изменило вид.
pub(super) struct Restyled {
    pub letters: Vec<Region>,
    pub lines: Vec<Region>,
}

impl Restyled {
    /// `None` — среди отличий есть то, чего код не выразит. Новый текст
    /// `typed` уже набран со своим оформлением.
    pub fn between(step: &Step<'_>, typed: Option<Range<usize>>) -> Option<Self> {
        let (mut letters, mut lines) = (Vec::new(), Vec::new());
        // Новый абзац отделён от того, в котором начался набор.
        let source = typed.as_ref().map(|own| locate(&step.was, own.start));
        let source = source.and_then(|own| step.was.paragraph(own.paragraph).ok());
        let mut start = 0;
        for own in step.now.paragraphs() {
            let end = start + own.text().chars().count();
            if let Some(was) = step.was.paragraph(own.id).ok().or(source)
                && was != own
            {
                if was.id == own.id && was.text() == own.text() {
                    letters.extend(changed(step, (was, own), start)?);
                }
                let own = paragraph(step, was, own)?;
                if !own.is_empty() {
                    lines.push(Region {
                        start,
                        end,
                        lines: own,
                    });
                }
            }
            start = end + 1;
        }
        Some(Self {
            letters: joined(letters),
            lines: joined(lines),
        })
    }
}

/// Соседние отрезки с одинаковыми строками. Между ними только конец абзаца.
fn joined(regions: Vec<Region>) -> Vec<Region> {
    let mut output: Vec<Region> = Vec::new();
    for own in regions {
        match output.last_mut() {
            Some(last) if last.end + 1 == own.start && last.lines == own.lines => {
                last.end = own.end;
            }
            _ => output.push(own),
        }
    }
    output
}

/// Оформление каждого знака.
fn spread(own: &Paragraph) -> Vec<&TextFormat> {
    let mut output = Vec::with_capacity(own.len());
    let mut at = 0;
    for run in own.content.runs() {
        let end = at + run.len;
        let text = own.text().get(at..end).unwrap_or_default();
        output.extend(text.chars().map(|_| &run.format));
        at = end;
    }
    output
}

fn changed(
    step: &Step<'_>,
    (was, now): (&Paragraph, &Paragraph),
    start: usize,
) -> Option<Vec<Region>> {
    // Сам рисунок или формула могли измениться без текста.
    if was.content.objects() != now.content.objects() {
        return None;
    }
    let pairs = spread(was).into_iter().zip(spread(now));
    let lines = pairs.map(|(old, new)| {
        if old == new {
            return Some(Vec::new());
        }
        let seen = step.was.text_format(was, old);
        font((old, &seen), (new, &step.now.text_format(now, new)))
    });
    let lines: Option<Vec<Vec<String>>> = lines.collect();
    let regions = stretches(lines?.into_iter());
    let regions = regions.into_iter().map(|(range, lines)| Region {
        start: start + range.start,
        end: start + range.end,
        lines,
    });
    Some(regions.collect())
}

/// Строки для `Selection.Font`: прямое и видимое оформление, прежнее и новое.
pub(super) fn font(
    (was, _): (&TextFormat, &TextFormat),
    (now, shown): (&TextFormat, &TextFormat),
) -> Option<Vec<String>> {
    let is_known = was.style == now.style
        && was.revision == now.revision
        && was.link == now.link
        && was.comments == now.comments
        && was.bookmarks == now.bookmarks
        && was.control == now.control;
    if !is_known {
        return None;
    }
    let mut output = Vec::new();
    if was.font != now.font {
        output.push(format!(".Name = {}", literal(shown.font.as_ref()?)));
    }
    if was.half_points != now.half_points {
        let own = f64::from(shown.half_points?) / 2.0;
        output.push(format!(".Size = {}", number(own)));
    }
    for (name, old, new, own) in [
        ("Bold", was.bold, now.bold, shown.bold),
        ("Italic", was.italic, now.italic, shown.italic),
        ("StrikeThrough", was.strike, now.strike, shown.strike),
    ] {
        if old != new {
            output.push(format!(".{name} = {}", truth(own.unwrap_or(false))));
        }
    }
    if was.underline != now.underline {
        let own = match shown.underline.unwrap_or(false) {
            true => "wdUnderlineSingle",
            false => "wdUnderlineNone",
        };
        output.push(format!(".Underline = {own}"));
    }
    if was.color != now.color {
        let own = shown.color.map_or("wdColorAutomatic".to_owned(), rgb);
        output.push(format!(".Color = {own}"));
    }
    Some(output)
}

/// Строки абзаца. Начатые с точки относятся к `ParagraphFormat`.
fn paragraph(step: &Step<'_>, was: &Paragraph, now: &Paragraph) -> Option<Vec<String>> {
    let is_same_place = was.id != now.id || (was.section == now.section && was.mark == now.mark);
    if !is_same_place || (was.id != now.id && now.section.is_some()) {
        return None;
    }
    let mut output = Vec::new();
    if was.style != now.style {
        let id = now.style.as_deref().or(step.now.default_style.as_deref())?;
        let name = &step.now.style(id)?.name;
        output.push(format!(
            "Selection.Style = ActiveDocument.Styles({})",
            literal(name)
        ));
    }
    let mark = |own: &Paragraph| own.list.as_ref().map(|own| (own.list.clone(), own.level));
    // Список мог прийти вместе со стилем.
    if mark(was) != mark(now) && was.style == now.style {
        list(step, was, now, &mut output)?;
    }
    if was.format != now.format {
        output.extend(layout(
            &was.format,
            &now.format,
            &step.now.paragraph_format(now),
        )?);
    }
    Some(output)
}

fn list(step: &Step<'_>, was: &Paragraph, now: &Paragraph, output: &mut Vec<String>) -> Option<()> {
    let target = "Selection.Range.ListFormat";
    let Some(new) = &now.list else {
        output.push(format!("{target}.RemoveNumbers"));
        return Some(());
    };
    let same = |own: &&ListMark| own.list == new.list;
    let level = match was.list.as_ref().filter(same) {
        Some(own) => own.level,
        None => {
            let member = match step.now.is_numbered(now) {
                true => "ApplyNumberDefault",
                false => "ApplyBulletDefault",
            };
            output.push(format!("{target}.{member}"));
            0
        }
    };
    for _ in level..new.level {
        output.push(format!("{target}.ListIndent"));
    }
    for _ in new.level..level {
        output.push(format!("{target}.ListOutdent"));
    }
    Some(())
}

fn layout(
    was: &ParagraphFormat,
    now: &ParagraphFormat,
    shown: &ParagraphFormat,
) -> Option<Vec<String>> {
    if was.tabs != now.tabs || was.custom_tabs != now.custom_tabs {
        return None;
    }
    let mut output = Vec::new();
    if was.alignment != now.alignment {
        let own = match shown.alignment.unwrap_or_default() {
            Alignment::Start => "wdAlignParagraphLeft",
            Alignment::Center => "wdAlignParagraphCenter",
            Alignment::End => "wdAlignParagraphRight",
            Alignment::Justify => "wdAlignParagraphJustify",
        };
        output.push(format!(".Alignment = {own}"));
    }
    for (name, old, new, own) in [
        (
            "SpaceBefore",
            was.space_before,
            now.space_before,
            shown.space_before,
        ),
        (
            "SpaceAfter",
            was.space_after,
            now.space_after,
            shown.space_after,
        ),
        (
            "LeftIndent",
            was.indent_start,
            now.indent_start,
            shown.indent_start,
        ),
        (
            "RightIndent",
            was.indent_end,
            now.indent_end,
            shown.indent_end,
        ),
        (
            "FirstLineIndent",
            was.indent_first,
            now.indent_first,
            shown.indent_first,
        ),
    ] {
        if old != new {
            output.push(format!(".{name} = {}", twips(own.unwrap_or(0))));
        }
    }
    if was.line != now.line {
        let (rule, size) = match shown.line.unwrap_or(LineSpacing::Multiple(240)) {
            LineSpacing::Multiple(240) => ("wdLineSpaceSingle", None),
            LineSpacing::Multiple(360) => ("wdLineSpace1pt5", None),
            LineSpacing::Multiple(480) => ("wdLineSpaceDouble", None),
            LineSpacing::Multiple(own) => ("wdLineSpaceMultiple", Some(own)),
            LineSpacing::Exact(own) => ("wdLineSpaceExactly", Some(own)),
            LineSpacing::AtLeast(own) => ("wdLineSpaceAtLeast", Some(own)),
        };
        output.push(format!(".LineSpacingRule = {rule}"));
        output.extend(size.map(|own| format!(".LineSpacing = {}", twips(own))));
    }
    for (name, old, new, own) in [
        (
            "KeepWithNext",
            was.keep_with_next,
            now.keep_with_next,
            shown.keep_with_next,
        ),
        (
            "KeepTogether",
            was.keep_lines,
            now.keep_lines,
            shown.keep_lines,
        ),
        (
            "PageBreakBefore",
            was.page_break_before,
            now.page_break_before,
            shown.page_break_before,
        ),
        (
            "WidowControl",
            was.widow_control,
            now.widow_control,
            shown.widow_control,
        ),
    ] {
        if old != new {
            output.push(format!(".{name} = {}", truth(own.unwrap_or(false))));
        }
    }
    Some(output)
}
