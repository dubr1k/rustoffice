//! Фигуры документа. Адрес — абзац с единственной фигурой или `p4/shape2`.

use ro_i18n::{Language, Phrase};
use ro_writer::figures::{Art, FigureChange};
use ro_writer::{
    Document, Float, ImageWrap, InlineObject, LayoutEdit, ParagraphId, Position, Selection, Shift,
};
use serde_json::{Value, json};

use super::look::{effects, effects_value};
use super::message;
use super::writer::single;
use crate::figure::{ShapeFields, art_name};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit};

/// Кегль новой фигуры: обычный размер текста Word.
const SIZE: u32 = 1100;

fn split(at: &str) -> Option<(&str, usize)> {
    let (paragraph, number) = at.trim().split_once("/shape")?;
    Some((paragraph, number.parse().ok().filter(|number| *number > 0)?))
}

pub(super) fn is_address(at: &str) -> bool {
    split(at).is_some()
}

/// Абзац, в котором стоит фигура.
pub(super) fn paragraph(at: &str) -> &str {
    split(at).map_or(at, |(paragraph, _)| paragraph)
}

fn address(id: ParagraphId, number: usize) -> String {
    format!("{id}/shape{number}")
}

fn find(document: &Document, at: &str) -> Result<(String, Selection), CommandError> {
    let id = single(document, paragraph(at))?;
    let shapes = document.shapes(id);
    let number = match (split(at), shapes.len()) {
        (Some((_, number)), _) => number,
        (None, 1) => 1,
        (None, 0) => {
            return Err(CommandError::invalid(&Phrase::new(
                "в абзаце нет фигуры",
                "the paragraph has no shape",
            )));
        }
        (None, _) => {
            return Err(CommandError::invalid(&Phrase::new(
                "в абзаце несколько фигур, укажите адрес вида p4/shape2",
                "the paragraph has several shapes, use an address such as p4/shape2",
            )));
        }
    };
    let found = shapes.get(number - 1).map(|(selection, _)| *selection);
    let found = found.ok_or_else(|| CommandError::unknown_address(at))?;
    Ok((address(id, number), found))
}

fn kind(object: &InlineObject) -> &str {
    let shape = object.shape.as_deref();
    shape.map_or("group", |own| art_name(&own.art))
}

fn text(object: &InlineObject) -> String {
    let shape = object.shape.as_deref();
    shape.map_or_else(String::new, |own| own.art.text())
}

pub(super) fn wrap_name(wrap: ImageWrap) -> &'static str {
    match wrap {
        ImageWrap::Inline => "inline",
        ImageWrap::Left => "left",
        ImageWrap::Right => "right",
        ImageWrap::Free(float) if float.is_behind => "behind",
        ImageWrap::Free(_) => "front",
    }
}

/// Положение по имени. Свободный объект остаётся там, где стоял.
pub(super) fn wrap(name: &str, known: Option<ImageWrap>) -> Option<ImageWrap> {
    let free = |is_behind| {
        let float = match known {
            Some(ImageWrap::Free(float)) => float,
            _ => Float::default(),
        };
        ImageWrap::Free(Float { is_behind, ..float })
    };
    Some(match name {
        "inline" => ImageWrap::Inline,
        "left" => ImageWrap::Left,
        "right" => ImageWrap::Right,
        "front" => free(false),
        "behind" => free(true),
        _ => return None,
    })
}

/// Фигуры абзаца для ответа `read`.
pub(super) fn describe(document: &Document, id: ParagraphId) -> Option<Value> {
    let shapes = document.shapes(id);
    let all = shapes.iter().enumerate().map(|(index, (_, object))| {
        let mut output = json!({
            "at": address(id, index + 1),
            "shape": kind(object),
            "text": text(object),
        });
        if let Some((width, height)) = object.size {
            output["size"] = json!([width, height]);
        }
        output["wrap"] = object.image_wrap.map_or("fixed", wrap_name).into();
        let shape = object.shape.as_deref();
        let figure = shape.and_then(|own| own.art.figure());
        if let Some(effects) = figure.and_then(|own| effects_value(&own.look)) {
            output["effects"] = effects;
        }
        if shape.is_some_and(|own| own.is_locked) {
            output["read_only"] = true.into();
        }
        output
    });
    let all: Vec<Value> = all.collect();
    (!all.is_empty()).then(|| all.into())
}

fn check(fields: &ShapeFields) -> Result<(), CommandError> {
    match fields.to.is_none() {
        true => Ok(()),
        false => Err(CommandError::invalid(&Phrase::new(
            "to относится к листу, в документе место задают wrap, x и y",
            "to belongs to sheets, in a document set wrap, x and y",
        ))),
    }
}

/// Правки размера и места, которые идут после правки вида.
fn layout(object: &InlineObject, fields: &ShapeFields) -> Result<Vec<LayoutEdit>, CommandError> {
    let twips = |points: f64| (points * 20.0).round().clamp(-1e6, 1e6) as i32;
    let mut output = Vec::new();
    if let Some((width, height)) = fields.dimensions()? {
        output.push(LayoutEdit::ImageWidth(twips(width)));
        output.push(LayoutEdit::ImageHeight(twips(height)));
    }
    let known = object.image_wrap;
    let mut next = match &fields.wrap {
        Some(name) => Some(wrap(name, known).ok_or_else(|| {
            CommandError::invalid(&Phrase::new(
                "wrap принимает inline, left, right, front, behind",
                "wrap takes inline, left, right, front, behind",
            ))
        })?),
        None => known,
    };
    if fields.x.is_some() || fields.y.is_some() {
        let Some(ImageWrap::Free(float)) = &mut next else {
            return Err(CommandError::invalid(&Phrase::new(
                "x и y задают вместе с wrap front или behind",
                "x and y need wrap front or behind",
            )));
        };
        let shift = |points: f64| {
            let points = points.clamp(-1584.0, 1584.0);
            Shift::At((points * f64::from(ro_writer::EMU)).round() as i64)
        };
        // Указанные отступы считаются от колонки и начала абзаца.
        if let Some(x) = fields.x {
            float.across = (Default::default(), shift(x));
        }
        if let Some(y) = fields.y {
            float.down = (Default::default(), shift(y));
        }
    }
    if next != known {
        output.extend(next.map(LayoutEdit::WrapImage));
    }
    Ok(output)
}

fn summary(document: &Document, at: &Selection) -> String {
    let shapes = document.shapes(at.head.paragraph);
    let found = shapes.iter().find(|(selection, _)| selection == at);
    let Some((_, object)) = found else {
        return String::new();
    };
    let (width, height) = object.size.unwrap_or_default();
    let place = object.image_wrap.map_or("fixed", wrap_name);
    let text = text(object);
    let own = format!("{}, {width} × {height}, {place}", kind(object));
    match text.is_empty() {
        true => own,
        false => format!("{own}, {text}"),
    }
}

fn arrange(
    scratch: &mut Scratch<Document>,
    at: &Selection,
    fields: &ShapeFields,
) -> Result<(), CommandError> {
    let shapes = scratch.model().shapes(at.head.paragraph);
    let found = shapes.iter().find(|(selection, _)| selection == at);
    let (_, object) = found.ok_or_else(|| CommandError::unknown_address(&fields.at))?;
    for edit in layout(object, fields)? {
        let done = scratch.model().layout_edit(at, &edit);
        scratch.commit(done.map_err(|error| message(&error))?)?;
    }
    Ok(())
}

pub(super) fn insert(
    scratch: &mut Scratch<Document>,
    fields: &ShapeFields,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    check(fields)?;
    let document = scratch.model();
    let id = single(document, &fields.at)?;
    let end = document.paragraph(id).map_err(|error| message(&error))?;
    let end = Position::new(id, end.text().len());
    let art = fields.art(SIZE)?.changed(&fields.look()?);
    let art = art.map_err(|error| CommandError::invalid(&error))?;
    let usual = match &art {
        Art::Diagram(_) => language.pick("Схема", "Diagram"),
        Art::Figure(own) if own.is_text_box => language.pick("Надпись", "Text box"),
        _ => language.pick("Фигура", "Shape"),
    };
    let label = fields.description.as_deref();
    let label = label.filter(|text| !text.is_empty()).unwrap_or(usual);
    let edit = document.insert_figure(end, art, label);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let shapes = scratch.model().shapes(id);
    let number = shapes.len();
    let at = shapes.last().map(|(selection, _)| *selection);
    let at = at.ok_or_else(|| CommandError::unknown_address(&fields.at))?;
    arrange(scratch, &at, fields)?;
    Ok(vec![Change {
        at: address(id, number),
        after: summary(scratch.model(), &at),
        ..Change::default()
    }])
}

/// Меняет вид, текст и место или удаляет.
pub(super) fn change(
    scratch: &mut Scratch<Document>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let at = match edit {
        Edit::Delete { at } => at,
        Edit::SetShape(fields) => &fields.at,
        Edit::SetShapeEffects(wanted) => &wanted.at,
        _ => return Err(CommandError::unknown_address("")),
    };
    let (address, at) = find(scratch.model(), at)?;
    let before = summary(scratch.model(), &at);
    let look = match edit {
        Edit::SetShape(fields) => {
            check(fields)?;
            if fields.description.is_some() {
                return Err(CommandError::invalid(&Phrase::new(
                    "описание фигуры документа задают при вставке",
                    "the description of a document shape is set when it is inserted",
                )));
            }
            fields.change()?
        }
        Edit::SetShapeEffects(wanted) => FigureChange {
            looks: effects(wanted)?,
            ..FigureChange::default()
        },
        _ => {
            let edit = scratch.model().delete_selection(&at);
            scratch.commit(edit.map_err(|error| message(&error))?)?;
            return Ok(vec![Change {
                at: address,
                before,
                after: language.pick("удалено", "deleted").to_owned(),
                ..Change::default()
            }]);
        }
    };
    if look != FigureChange::default() {
        let edit = scratch.model().change_figure(&at, &look);
        scratch.commit(edit.map_err(|error| message(&error))?)?;
    }
    if let Edit::SetShape(fields) = edit {
        arrange(scratch, &at, fields)?;
    }
    Ok(vec![Change {
        at: address,
        before,
        after: summary(scratch.model(), &at),
        ..Change::default()
    }])
}
