//! Поля и закладки DOCX для CLI и MCP.

use std::collections::HashMap;

use ro_i18n::Phrase;
use ro_writer::{
    Caption, CaptionKind, ContentsKind, Document, FieldPart, IndexMark, Paragraph, ParagraphId,
    ReferenceTarget, ReferenceView, Selection, WriterTransaction,
};
use serde_json::{Value, json};

use super::message;
use super::writer::{part, single};
use crate::scratch::Scratch;
use crate::{Change, CommandError, ReferenceShow};

/// Поля абзаца: код и показанное значение. `None`, если их нет.
pub(super) fn describe(paragraph: &Paragraph) -> Option<Vec<Value>> {
    let objects = paragraph.content.objects().iter();
    let fields: Vec<Value> = objects
        .filter_map(|object| match (&object.field, object.code()) {
            (_, Some(code)) => Some(json!({"code": code, "text": object.label})),
            // Оглавление начинается в одном абзаце, а кончается в другом.
            (Some(field), None) if field.part == FieldPart::Open => {
                Some(json!({"code": field.code, "block": true}))
            }
            _ => None,
        })
        .collect();
    (!fields.is_empty()).then_some(fields)
}

/// Имена закладок, которые начинаются или продолжаются в абзаце. Служебные
/// закладки оглавления пропускаются.
pub(super) fn bookmarks(paragraph: &Paragraph) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    let runs = paragraph.content.runs().iter();
    for name in runs.flat_map(|run| &run.format.bookmarks) {
        if !name.starts_with('_') && names.iter().all(|known| **known != **name) {
            names.push(name.to_string());
        }
    }
    (!names.is_empty()).then_some(names)
}

fn line(document: &Document, id: ParagraphId) -> String {
    let paragraph = document.paragraph(id);
    paragraph.map_or_else(|_| String::new(), |own| own.content.line())
}

pub(super) fn insert(
    scratch: &mut Scratch<Document>,
    at: &str,
    find: Option<&str>,
    code: &str,
) -> Result<Vec<Change>, CommandError> {
    let id = single(scratch.model(), at)?;
    let end = part(scratch.model(), id, find)?.end;
    let before = line(scratch.model(), id);
    let edit = scratch
        .model()
        .insert_field(&Selection::within(id, end..end), code);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: id.to_string(),
        before,
        after: line(scratch.model(), id),
        ..Change::default()
    }])
}

pub(super) fn update(scratch: &mut Scratch<Document>) -> Result<Vec<Change>, CommandError> {
    let old: Vec<(ParagraphId, String)> = {
        let paragraphs = scratch.model().paragraphs().iter();
        let marked = paragraphs.filter(|paragraph| describe(paragraph).is_some());
        marked
            .map(|paragraph| (paragraph.id, paragraph.content.line()))
            .collect()
    };
    let edit = scratch.model().refresh_fields();
    let edit = edit.map_err(|error| message(&error))?;
    if edit.operations.is_empty() {
        return Ok(Vec::new());
    }
    scratch.commit(edit)?;
    let model = scratch.model();
    let changes = old.into_iter().map(|(id, before)| Change {
        at: id.to_string(),
        before,
        after: line(model, id),
        ..Change::default()
    });
    Ok(changes
        .filter(|change| change.before != change.after)
        .collect())
}

/// Ставит закладку на текст. Без адреса снимает её.
pub(super) fn anchor(
    scratch: &mut Scratch<Document>,
    name: &str,
    at: Option<&str>,
    find: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    let known = model.bookmark(name);
    let (id, edit) = match at {
        Some(at) => {
            let id = single(model, at)?;
            let range = part(model, id, find)?;
            (id, model.set_bookmark(&Selection::within(id, range), name))
        }
        None => {
            let id = known
                .as_ref()
                .map_or_else(ParagraphId::default, |own| own.from.paragraph);
            (id, model.remove_bookmark(name))
        }
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: id.to_string(),
        before: known.map(|own| own.name.to_string()).unwrap_or_default(),
        after: at.map(|_| name.trim().to_owned()).unwrap_or_default(),
        ..Change::default()
    }])
}

/// Правка, которая добавляет абзацы и меняет поля в остальных.
pub(super) fn spread(
    scratch: &mut Scratch<Document>,
    edit: WriterTransaction,
) -> Result<Vec<Change>, CommandError> {
    let before: HashMap<ParagraphId, String> = {
        let paragraphs = scratch.model().paragraphs().iter();
        paragraphs.map(|own| (own.id, own.content.line())).collect()
    };
    scratch.commit(edit)?;
    let paragraphs = scratch.model().paragraphs().iter();
    let changes = paragraphs.filter_map(|own| {
        let after = own.content.line();
        let known = before.get(&own.id);
        (known != Some(&after)).then(|| Change {
            at: own.id.to_string(),
            before: known.cloned().unwrap_or_default(),
            after,
            ..Change::default()
        })
    });
    Ok(changes.collect())
}

/// Место новой подписи или оглавления: абзац или таблица `t1`.
fn block(document: &Document, at: &str) -> Result<Selection, CommandError> {
    let table = at.strip_prefix('t').and_then(|number| number.parse().ok());
    let table = table.and_then(|number: u32| number.checked_sub(1));
    let id = match table {
        Some(number) => {
            let mut all = document.paragraphs().iter();
            let own = all.find(
                |own| matches!(own.place, ro_writer::Place::Cell { table, .. } if table == number),
            );
            own.map(|own| own.id)
                .ok_or_else(|| CommandError::unknown_address(at))?
        }
        None => single(document, at)?,
    };
    Ok(Selection::within(id, 0..0))
}

pub(super) fn contents(
    scratch: &mut Scratch<Document>,
    at: &str,
    levels: Option<u8>,
    label: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let kind = match (levels, label) {
        (Some(_), Some(_)) => {
            return Err(CommandError::invalid(&Phrase::new(
                "укажите либо levels, либо label",
                "pass either levels or label",
            )));
        }
        (None, Some(label)) => ContentsKind::Captions(label.to_owned()),
        (levels, None) => ContentsKind::Headings(levels.unwrap_or(3)),
    };
    if let ContentsKind::Headings(levels) = kind
        && !(1..=9).contains(&levels)
    {
        return Err(CommandError::invalid(&Phrase::new(
            "levels принимает от 1 до 9",
            "levels takes 1 to 9",
        )));
    }
    let model = scratch.model();
    let place = Selection::within(single(model, at)?, 0..0);
    let edit = model.insert_contents(&place, &kind);
    spread(scratch, edit.map_err(|error| message(&error))?)
}

pub(super) fn caption(
    scratch: &mut Scratch<Document>,
    at: &str,
    label: Option<&str>,
    text: Option<&str>,
    is_above: bool,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    let usual = match at.starts_with('t') {
        true => CaptionKind::Table,
        false => CaptionKind::Figure,
    };
    let usual = usual.title().get(model.surroundings.language);
    let caption = Caption {
        label: label.unwrap_or(usual).to_owned(),
        text: text.unwrap_or_default().to_owned(),
        is_above,
    };
    let edit = model.insert_caption(&block(model, at)?, &caption);
    spread(scratch, edit.map_err(|error| message(&error))?)
}

pub(super) fn reference(
    scratch: &mut Scratch<Document>,
    at: &str,
    find: Option<&str>,
    to: &str,
    show: Option<ReferenceShow>,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    let id = single(model, at)?;
    let end = part(model, id, find)?.end;
    let target = match single(model, to) {
        Ok(id) => ReferenceTarget::Paragraph(id),
        Err(_) => ReferenceTarget::Bookmark(to.to_owned()),
    };
    let view = match show {
        None | Some(ReferenceShow::Text) => ReferenceView::Text,
        Some(ReferenceShow::Label) => ReferenceView::Label,
        Some(ReferenceShow::Number) => ReferenceView::Number,
        Some(ReferenceShow::Page) => ReferenceView::Page,
    };
    let edit = model.insert_reference(&Selection::within(id, end..end), &target, view);
    spread(scratch, edit.map_err(|error| message(&error))?)
}

/// Отмечает термин указателя. Пустой термин снимает отметки абзаца.
pub(super) fn index_mark(
    scratch: &mut Scratch<Document>,
    at: &str,
    find: Option<&str>,
    entry: Option<&str>,
    is_everywhere: bool,
) -> Result<Vec<Change>, CommandError> {
    let id = single(scratch.model(), at)?;
    let marks = |document: &Document| {
        let own = document.paragraph(id).ok();
        let marks = own.map(|own| document.index_marks(own)).unwrap_or_default();
        let texts: Vec<String> = marks.into_iter().map(|(_, text)| text).collect();
        texts.join("; ")
    };
    let before = marks(scratch.model());
    if entry.is_some_and(|entry| entry.trim().is_empty()) {
        loop {
            let model = scratch.model();
            let own = model.paragraph(id).map_err(|error| message(&error))?;
            let Some((place, _)) = model.index_marks(own).pop() else {
                break;
            };
            let edit = model.unmark_index(place);
            scratch.commit(edit.map_err(|error| message(&error))?)?;
        }
    } else {
        let model = scratch.model();
        // Двоеточие найденного текста уровней не разделяет.
        let found = find.map(|find| find.replace(':', "\\:"));
        let text = entry.map(str::to_owned).or(found);
        let text = text.ok_or_else(|| {
            CommandError::invalid(&Phrase::new("укажите find или entry", "pass find or entry"))
        })?;
        let end = part(model, id, find)?.end;
        let mark = IndexMark {
            text,
            is_everywhere,
        };
        let edit = model.mark_index(&Selection::within(id, end..end), &mark);
        scratch.commit(edit.map_err(|error| message(&error))?)?;
    }
    Ok(vec![Change {
        at: id.to_string(),
        before,
        after: marks(scratch.model()),
        ..Change::default()
    }])
}

pub(super) fn index(
    scratch: &mut Scratch<Document>,
    at: &str,
    columns: Option<u8>,
) -> Result<Vec<Change>, CommandError> {
    let columns = columns.unwrap_or(2);
    if !(1..=4).contains(&columns) {
        return Err(CommandError::invalid(&Phrase::new(
            "columns принимает от 1 до 4",
            "columns takes 1 to 4",
        )));
    }
    let model = scratch.model();
    let place = Selection::within(single(model, at)?, 0..0);
    let edit = model.insert_index(&place, columns);
    spread(scratch, edit.map_err(|error| message(&error))?)
}
