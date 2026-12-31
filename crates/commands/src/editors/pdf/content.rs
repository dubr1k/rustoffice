//! Строки и изображения самой страницы: `2/5` и `2/i1`.

use ro_documents::Opened;
use ro_pdf::{Document, LineChange, Operation, Page, Part, PdfTransaction, Picture, Point, Rect};
use ro_pdf_format::PdfFile;
use ro_session::Session;

use super::page_index;
use crate::editors::message;
use crate::formatting::parse_color;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Item};

/// Страница и её часть. `None` — адрес другого вида.
pub(super) fn part(document: &Document, at: &str) -> Option<Result<(usize, Part), CommandError>> {
    let (page, part) = at.split_once('/')?;
    let page: usize = page.parse().ok()?;
    let number = |text: &str| text.parse::<usize>().ok()?.checked_sub(1);
    let part = match part.strip_prefix('i') {
        Some(image) => Part::Image(number(image)?),
        None => Part::Line(number(part)?),
    };
    Some(page_index(document, page).and_then(|index| {
        let known = document.pages[index].part_rect(part);
        let found = known.map(|_| (index, part));
        found.ok_or_else(|| CommandError::unknown_address(at))
    }))
}

/// Изображения страницы со своими адресами.
pub(super) fn images(number: usize, page: &Page) -> impl Iterator<Item = Item> {
    page.shown_images().map(move |(index, rect)| {
        let at = format!("{number}/i{}", index + 1);
        Item::new(at, "image", String::new())
            .with("page", number)
            .with("rect", super::sides(rect))
    })
}

fn text(document: &Document, page: usize, part: Part) -> String {
    match part {
        Part::Line(line) => document.pages[page].text[line].text.clone(),
        Part::Image(_) => String::new(),
    }
}

/// Одно изменение с прежним и новым видом.
fn report(before: &Document, after: &Document, at: &str, (page, part): (usize, Part)) -> Change {
    let place = |document: &Document| document.pages[page].part_rect(part);
    let is_line = matches!(part, Part::Line(_));
    let shown = |document: &Document| match (place(document), is_line) {
        (_, true) => text(document, page, part),
        (Some(rect), false) => format!("image, {:?}", super::sides(&rect)),
        (None, false) => String::new(),
    };
    Change {
        at: at.to_owned(),
        before: shown(before),
        after: shown(after),
        rect: place(after).map(|rect| super::sides(&rect)),
        ..Change::default()
    }
}

pub(super) fn set_text(
    scratch: &mut Scratch<Document>,
    at: &str,
    (page, part): (usize, Part),
    text: &str,
) -> Result<Vec<Change>, CommandError> {
    let Part::Line(line) = part else {
        return Err(CommandError::unknown_address(at));
    };
    let change = LineChange {
        text: Some(text.to_owned()),
        ..LineChange::default()
    };
    let before = scratch.model().clone();
    let edit = scratch.model().change_line(page, line, &change);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(vec![report(&before, scratch.model(), at, (page, part))])
}

/// Протокол с отдельным адресом для каждой изменённой строки, включая удалённые.
pub(super) fn paragraph(
    scratch: &mut Scratch<Document>,
    at: &str,
    lines: usize,
    (column, next_column): (bool, Option<&str>),
    text: &str,
    width: Option<f32>,
    font: ro_pdf::ParagraphFont,
) -> Result<Vec<Change>, CommandError> {
    let Some(Ok((page, Part::Line(first)))) = part(scratch.model(), at) else {
        return Err(CommandError::unknown_address(at));
    };
    let end = first
        .checked_add(lines)
        .ok_or_else(|| CommandError::unknown_address(at))?;
    if lines > ro_pdf::Paragraph::MAX_LINES {
        return Err(CommandError::unknown_address(at));
    }
    let sheet = &scratch.model().pages[page];
    let indices = if column {
        sheet
            .column_from(first, lines)
            .map_err(|error| message(&error))?
    } else {
        (first..end).collect()
    };
    let next = if let Some(address) = next_column {
        let invalid = || {
            CommandError::invalid(&ro_i18n::Phrase::new(
                "для next_column укажите column=true, 2–50 строк и первую строку соседней правой колонки на той же странице",
                "next_column requires column=true, 2–50 lines and the first line of the adjacent right column on the same page",
            ))
        };
        let Some(Ok((other, Part::Line(start)))) = part(scratch.model(), address) else {
            return Err(invalid());
        };
        if !column || other != page {
            return Err(invalid());
        }
        sheet
            .next_column(&indices)
            .filter(|right| right.first() == Some(&start))
            .ok_or_else(invalid)?
    } else {
        Vec::new()
    };
    let input = ro_pdf::Paragraph {
        lines: indices,
        text: text.to_owned(),
        width,
        font,
    };
    let edit = scratch
        .model()
        .change_columns(page, &input, &next)
        .map_err(|error| message(&error))?;
    let before = scratch.model().clone();
    scratch.commit(edit)?;
    let changed = input.lines.into_iter().chain(next).filter(|line| {
        before.pages[page].line_edits.get(line) != scratch.model().pages[page].line_edits.get(line)
    });
    Ok(changed
        .map(|line| {
            let address = format!("{}/{}", page + 1, line + 1);
            report(&before, scratch.model(), &address, (page, Part::Line(line)))
        })
        .collect())
}

pub(super) fn remove(
    scratch: &mut Scratch<Document>,
    at: &str,
    (page, part): (usize, Part),
) -> Result<Vec<Change>, CommandError> {
    let before = scratch.model().clone();
    let edit = scratch.model().remove_part(page, part);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(vec![report(&before, scratch.model(), at, (page, part))])
}

/// Новый вид строки или изображения.
pub(super) struct Look<'e> {
    pub color: Option<&'e str>,
    pub size: Option<f32>,
    pub rect: Option<Rect>,
    pub picture: Option<Picture>,
}

pub(super) fn set(
    scratch: &mut Scratch<Document>,
    at: &str,
    look: Look<'_>,
) -> Result<Vec<Change>, CommandError> {
    let found = part(scratch.model(), at);
    let (page, part) = found.ok_or_else(|| CommandError::unknown_address(at))??;
    let is_line = matches!(part, Part::Line(_));
    let is_empty = match is_line {
        true => look.color.is_none() && look.size.is_none() && look.rect.is_none(),
        false => look.rect.is_none() && look.picture.is_none(),
    };
    let is_foreign = match is_line {
        true => look.picture.is_some(),
        false => look.color.is_some() || look.size.is_some(),
    };
    if is_empty || is_foreign {
        return Err(CommandError::invalid(&ro_i18n::Phrase::new(
            "у строки меняются rect, size и color, у изображения — rect и image",
            "a line takes rect, size and color, an image takes rect and image",
        )));
    }
    let before = scratch.model().clone();
    let model = scratch.model();
    let edit = match (part, look.picture) {
        (Part::Line(line), _) => {
            let change = LineChange {
                text: None,
                corner: look.rect.map(|rect| Point {
                    x: rect.x,
                    y: rect.y,
                }),
                size: look.size,
                color: look.color.map(parse_color).transpose()?,
            };
            model.change_line(page, line, &change)
        }
        (Part::Image(image), Some(picture)) => model.swap_image(page, image, picture, look.rect),
        (Part::Image(image), None) => {
            // Растянутое изображение агент не увидит, поэтому пропорции остаются.
            let known = model.pages[page].part_rect(part).unwrap_or_default();
            let area = look.rect.unwrap_or(known);
            let area = area.fitted(known.width.max(0.1), known.height.max(0.1));
            model.place_image(page, image, area)
        }
    };
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(vec![report(&before, scratch.model(), at, (page, part))])
}

/// Отказывает заранее, если строку или изображение не удастся записать.
pub(crate) fn check_content(
    opened: &Opened<PdfFile, Document>,
    transaction: &PdfTransaction,
) -> Result<(), CommandError> {
    let is_content = |operation: &Operation| {
        matches!(
            operation,
            Operation::SetLine { .. } | Operation::SetImage { .. }
        )
    };
    if !transaction.operations.iter().any(is_content) {
        return Ok(());
    }
    let mut session = Session::new(opened.session.model().clone());
    let done = session.commit(transaction.clone());
    done.map_err(|error| message(&error))?;
    let mut pages = session.model().pages.iter();
    pages.try_for_each(|page| {
        let checked = opened.file.check(page);
        checked.map_err(|error| CommandError::invalid(&error))
    })
}
