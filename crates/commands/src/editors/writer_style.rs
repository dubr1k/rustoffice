//! Стили документа для CLI и MCP. Адрес списка — `styles`, одного стиля —
//! `style:Heading1`.

use ro_i18n::{Language, Phrase};
use ro_writer::{
    Alignment, Document, FormatChange, LayoutEdit, LineSpacing, PageRule, Selection, Style,
    StyleChange, StyleEdit, StyleKind,
};

use super::message;
use crate::formatting::parse_color;
use crate::scratch::Scratch;
use crate::styling::{StyleSettings, StyleTarget};
use crate::{Change, CommandError, Item, TextAlign};

const ALL: &str = "styles";
const ONE: &str = "style:";
const NONE: &str = "none";

/// Стиль по имени на любом из языков или идентификатору.
pub(super) fn find<'a>(document: &'a Document, name: &str) -> Result<&'a Style, CommandError> {
    let name = name.strip_prefix(ONE).unwrap_or(name).to_lowercase();
    let same = |other: &str| other.to_lowercase() == name;
    let mut styles = document.styles.iter();
    let found = styles.find(|style| {
        let mut names = Language::ALL
            .iter()
            .map(|language| style.display_name(*language));
        same(&style.id) || same(&style.name) || names.any(|name| same(&name))
    });
    found.ok_or_else(|| CommandError::unknown_address(&name))
}

/// Стили по адресу. `None` — это адрес не стиля.
pub(super) fn select<'a>(
    document: &'a Document,
    at: &str,
) -> Option<Result<Vec<&'a Style>, CommandError>> {
    if at == ALL {
        return Some(Ok(document.styles.iter().collect()));
    }
    at.starts_with(ONE)
        .then(|| find(document, at).map(|style| vec![style]))
}

pub(super) fn describe(document: &Document, style: &Style, language: Language) -> Item {
    let name = |id: &Option<String>| {
        let style = id.as_deref().and_then(|id| document.style(id));
        style.map(|style| style.display_name(language).into_owned())
    };
    let kind = match style.kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
    };
    let points = |value: Option<i32>| value.map(|value| f64::from(value) / 20.0);
    let (text, paragraph) = (&style.text, &style.paragraph);
    let align = paragraph.alignment.map(|align| match align {
        Alignment::Start => "start",
        Alignment::Center => "center",
        Alignment::End => "end",
        Alignment::Justify => "justify",
    });
    let line = match paragraph.line {
        Some(LineSpacing::Multiple(line)) => Some(f64::from(line) / 240.0),
        _ => None,
    };
    let set = |value: Option<bool>| value.filter(|value| *value);
    Item::new(
        format!("{ONE}{}", style.id),
        "style",
        style.display_name(language),
    )
    .with("style_kind", kind)
    .maybe("based_on", name(&style.parent))
    .maybe("next", name(&style.next))
    .maybe("heading", style.heading)
    .maybe("is_custom", set(Some(style.is_custom)))
    .maybe("is_numbered", set(Some(style.list.is_some())))
    .maybe("font", text.font.clone())
    .maybe("size", text.half_points.map(|half| f64::from(half) / 2.0))
    .maybe("bold", set(text.bold))
    .maybe("italic", set(text.italic))
    .maybe("underline", set(text.underline))
    .maybe("strike", set(text.strike))
    .maybe(
        "color",
        text.color
            .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")),
    )
    .maybe("align", align)
    .maybe(
        "before",
        points(
            paragraph
                .space_before
                .filter(|_| paragraph.auto_before != Some(true)),
        ),
    )
    .maybe(
        "after",
        points(
            paragraph
                .space_after
                .filter(|_| paragraph.auto_after != Some(true)),
        ),
    )
    .maybe(
        "before_mode",
        (paragraph.auto_before == Some(true)).then_some("auto"),
    )
    .maybe(
        "after_mode",
        (paragraph.auto_after == Some(true)).then_some("auto"),
    )
    .maybe("left", points(paragraph.indent_start))
    .maybe("right", points(paragraph.indent_end))
    .maybe("first", points(paragraph.indent_first))
    .maybe("line", line)
    .maybe("page_break_before", set(paragraph.page_break_before))
}

fn twips(points: f64) -> Result<i32, CommandError> {
    let value = points * 20.0;
    // Точные пределы каждого свойства проверяет модель.
    if !value.is_finite() || value.abs() > 31680.0 {
        return Err(CommandError::invalid(&Phrase::new(
            "отступы и интервалы не больше 1584 пунктов",
            "indents and spacing are limited to 1584 points",
        )));
    }
    Ok(value.round() as i32)
}

fn related(document: &Document, name: &str) -> Result<Option<String>, CommandError> {
    match find(document, name) {
        Ok(style) => Ok(Some(style.id.clone())),
        Err(_) if name.eq_ignore_ascii_case(NONE) => Ok(None),
        Err(error) => Err(error),
    }
}

fn changes(document: &Document, wanted: &StyleSettings) -> Result<Vec<StyleChange>, CommandError> {
    let mut output = Vec::new();
    if let Some(name) = &wanted.name {
        output.push(StyleChange::Name(name.clone()));
    }
    if let Some(next) = &wanted.next {
        output.push(StyleChange::Next(related(document, next)?));
    }
    let half_points = match wanted.size {
        Some(size) if !(1.0..=1638.0).contains(&size) => {
            return Err(CommandError::invalid(&Phrase::new(
                "кегль от 1 до 1638 пунктов",
                "font size must be between 1 and 1638 points",
            )));
        }
        size => size.map(|size| (size * 2.0).round() as u16),
    };
    let color = wanted.color.as_deref().map(parse_color).transpose()?;
    let text = [
        wanted.font.clone().map(FormatChange::Font),
        half_points.map(FormatChange::HalfPoints),
        wanted.bold.map(FormatChange::Bold),
        wanted.italic.map(FormatChange::Italic),
        wanted.underline.map(FormatChange::Underline),
        wanted.strike.map(FormatChange::Strike),
        color.map(FormatChange::Color),
    ];
    output.extend(text.into_iter().flatten().map(StyleChange::Text));
    if let Some(align) = wanted.align {
        output.push(StyleChange::Align(match align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
            TextAlign::Justify => Alignment::Justify,
        }));
    }
    for (mode, number, auto, inherit) in [
        (
            &wanted.before_mode,
            wanted.before,
            LayoutEdit::AutoBefore,
            LayoutEdit::InheritBefore,
        ),
        (
            &wanted.after_mode,
            wanted.after,
            LayoutEdit::AutoAfter,
            LayoutEdit::InheritAfter,
        ),
    ] {
        let edit = match (mode.as_deref(), number) {
            (None, _) => continue,
            (Some("auto"), None) => auto,
            (Some("inherit"), None) => inherit,
            _ => {
                return Err(CommandError::invalid(&Phrase::new(
                    "Укажите интервал числом или выберите режим auto или inherit для этой стороны",
                    "Specify a number or choose auto or inherit for this side",
                )));
            }
        };
        output.push(StyleChange::Layout(edit));
    }
    type Make = fn(i32) -> LayoutEdit;
    let lengths: [(Option<f64>, Make); 5] = [
        (wanted.before, LayoutEdit::Before),
        (wanted.after, LayoutEdit::After),
        (wanted.left, LayoutEdit::Left),
        (wanted.right, LayoutEdit::Right),
        (wanted.first, LayoutEdit::First),
    ];
    for (value, make) in lengths {
        if let Some(value) = value {
            output.push(StyleChange::Layout(make(twips(value)?)));
        }
    }
    if let Some(line) = wanted.line {
        // Одинарный интервал — 240 долей, двадцатая доля пункта — 1/20.
        let line = LineSpacing::Multiple(twips(line * 12.0)?);
        output.push(StyleChange::Layout(LayoutEdit::Line(line)));
    }
    let rules = [
        (PageRule::KeepNext, wanted.keep_next),
        (PageRule::KeepLines, wanted.keep_lines),
        (PageRule::BreakBefore, wanted.page_break_before),
        (PageRule::WidowControl, wanted.widow_control),
    ];
    let rules = rules.into_iter();
    output.extend(rules.filter_map(|(rule, value)| Some(StyleChange::Rule(rule, value?))));
    Ok(output)
}

pub(super) fn add(
    scratch: &mut Scratch<Document>,
    wanted: &StyleSettings,
) -> Result<Vec<Change>, CommandError> {
    if wanted.name.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "имя нового стиля указывается в style",
            "give the name of the new style in style",
        )));
    }
    let kind = match wanted.kind {
        Some(StyleTarget::Character) => StyleKind::Character,
        _ => StyleKind::Paragraph,
    };
    let document = scratch.model();
    let parent = match &wanted.based_on {
        Some(name) => related(document, name)?,
        None => None,
    };
    let style = document.new_style(&wanted.style, kind, parent.as_deref());
    let mut style = style.map_err(|error| message(&error))?;
    if wanted.based_on.is_some() {
        // Явное `none` убирает и образец по умолчанию.
        style.parent = parent;
    }
    let id = style.id.clone();
    let edit = document.add_style(style);
    scratch.commit(edit)?;
    let changes = changes(scratch.model(), wanted)?;
    let edit = scratch.model().change_style(&id, &changes);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: format!("{ONE}{id}"),
        before: String::new(),
        after: wanted.style.trim().to_owned(),
        ..Change::default()
    }])
}

pub(super) fn edit(
    scratch: &mut Scratch<Document>,
    wanted: &StyleSettings,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let style = find(document, &wanted.style)?;
    if wanted.kind.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "вид известного стиля не меняется",
            "the kind of an existing style cannot change",
        )));
    }
    let (id, before) = (style.id.clone(), style.display_name(language).into_owned());
    let mut changes = changes(document, wanted)?;
    if let Some(parent) = &wanted.based_on {
        changes.push(StyleChange::Parent(related(document, parent)?));
    }
    let edit = document.change_style(&id, &changes);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: format!("{ONE}{id}"),
        before,
        after: wanted.summary(),
        ..Change::default()
    }])
}

pub(super) fn remove(
    scratch: &mut Scratch<Document>,
    name: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let style = find(scratch.model(), name)?;
    let change = Change {
        at: format!("{ONE}{}", style.id),
        before: style.display_name(language).into_owned(),
        ..Change::default()
    };
    let edit = StyleEdit::Remove(style.id.clone());
    run(scratch, &edit)?;
    Ok(vec![change])
}

/// Номера заголовков. В ответе заголовки, номер которых изменился.
pub(super) fn number(
    scratch: &mut Scratch<Document>,
    enabled: bool,
) -> Result<Vec<Change>, CommandError> {
    let labels = |document: &Document| {
        let paragraphs = document.paragraphs().iter();
        let labels = paragraphs.map(|paragraph| {
            let mark = paragraph.list.as_ref();
            mark.map(|mark| mark.label.clone()).unwrap_or_default()
        });
        labels.collect::<Vec<String>>()
    };
    if scratch.model().has_numbered_headings() == Some(enabled) {
        return Ok(Vec::new());
    }
    let before = labels(scratch.model());
    run(scratch, &StyleEdit::NumberHeadings(enabled))?;
    let after = labels(scratch.model());
    let paragraphs = scratch.model().paragraphs().iter();
    let changes = paragraphs.zip(before.into_iter().zip(after));
    Ok(changes
        .filter(|(_, (before, after))| before != after)
        .map(|(paragraph, (before, after))| Change {
            at: paragraph.id.to_string(),
            before,
            after,
            ..Change::default()
        })
        .collect())
}

fn run(scratch: &mut Scratch<Document>, edit: &StyleEdit) -> Result<(), CommandError> {
    let document = scratch.model();
    let first = document.paragraphs().first();
    let Some(first) = first.map(|paragraph| paragraph.id) else {
        return Ok(());
    };
    let edit = document.edit_style(&Selection::within(first, 0..0), edit);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(())
}
