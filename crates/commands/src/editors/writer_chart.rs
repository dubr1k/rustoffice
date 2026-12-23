//! Диаграммы документа. Адрес диаграммы — абзац, в котором она стоит.

use ro_i18n::{Language, Phrase};
use ro_writer::{Document, LayoutEdit, Position, Selection, WriterTransaction};
use serde_json::Value;

use super::chart_data::{self, Look};
use super::message;
use super::writer::{change as step, single};
use crate::chart::ChartFields;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

/// Кегль надписей новой диаграммы в сотых долях пункта.
const SIZE: u32 = 1000;

/// Вид диаграммы и её размер для ответа `read`.
pub(super) fn describe(document: &Document, at: &Selection) -> Option<Value> {
    let chart = document.chart(at)?;
    let mut output = chart_data::describe(&chart.look);
    if let Some((width, height)) = document.image_size(at) {
        output["size"] = serde_json::json!([width, height]);
    }
    if chart.source.is_none() {
        output["read_only"] = true.into();
    }
    let values = chart.look.series.iter().map(|own| &own.values.points);
    output["values"] = serde_json::json!(values.collect::<Vec<_>>());
    Some(output)
}

/// Ширина и высота в двадцатых долях пункта.
fn size(fields: &ChartFields) -> Result<[Option<LayoutEdit>; 2], CommandError> {
    let twips = |points: f64| (points * 20.0).round().clamp(0.0, 1e6) as i32;
    let size = fields.size()?;
    Ok([
        size.map(|(width, _)| LayoutEdit::ImageWidth(twips(width))),
        size.map(|(_, height)| LayoutEdit::ImageHeight(twips(height))),
    ])
}

fn check(fields: &ChartFields) -> Result<(), CommandError> {
    match fields.to.is_none() && fields.rect.is_none() {
        true => Ok(()),
        false => Err(CommandError::invalid(&Phrase::new(
            "диаграмма стоит в тексте абзаца, её место не задают, размер — width и height",
            "the chart sits in the paragraph text: it has no position, set width and height instead",
        ))),
    }
}

/// Меняет размер и собирает одну запись о правке.
fn finish(
    scratch: &mut Scratch<Document>,
    fields: &ChartFields,
    first: impl FnOnce(&Document) -> Result<WriterTransaction, CommandError>,
) -> Result<Vec<Change>, CommandError> {
    let sides = size(fields)?;
    let id = single(scratch.model(), &fields.at)?;
    let at = Selection::within(id, 0..0);
    let before = summary(scratch.model(), &at);
    let mut changes = step(scratch, id, first)?;
    for side in sides.into_iter().flatten() {
        step(scratch, id, |document| {
            document
                .layout_edit(&at, &side)
                .map_err(|error| message(&error))
        })?;
    }
    if let Some(change) = changes.first_mut() {
        change.before = before;
        change.after = summary(scratch.model(), &at);
    }
    Ok(changes)
}

pub(super) fn insert(
    scratch: &mut Scratch<Document>,
    fields: &ChartFields,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    check(fields)?;
    finish(scratch, fields, |document| {
        let id = single(document, &fields.at)?;
        let paragraph = document.paragraph(id).map_err(|error| message(&error))?;
        let framed = paragraph.content.objects().iter();
        if framed.filter(|own| own.kind.is_framed()).count() > 0 {
            return Err(CommandError::invalid(&Phrase::new(
                "в абзаце уже есть рисунок или диаграмма, добавьте для новой отдельный абзац",
                "the paragraph already has a picture or a chart, add another paragraph for the new one",
            )));
        }
        let look = Look {
            theme: &document.theme,
            size: SIZE,
        };
        let made = chart_data::create(fields, &look, language)?;
        let label = made.0.title.clone();
        let label = label.unwrap_or_else(|| language.pick("Диаграмма", "Chart").to_owned());
        let end = Position::new(id, paragraph.text().len());
        let edit = document.insert_chart(end, made, &label);
        edit.map_err(|error| message(&error))
    })
}

pub(super) fn change(
    scratch: &mut Scratch<Document>,
    fields: &ChartFields,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    check(fields)?;
    finish(scratch, fields, |document| {
        let at = Selection::within(single(document, &fields.at)?, 0..0);
        let known = document.chart(&at);
        let known = known.and_then(|own| Some((&own.look, own.source.as_deref()?)));
        let known = known.ok_or_else(|| {
            CommandError::invalid(&Phrase::new(
                "в абзаце нет одной диаграммы, либо её данные связаны с другим файлом",
                "the paragraph has no single chart, or the chart data is linked to another file",
            ))
        })?;
        let made = chart_data::change(known, fields, &document.theme, language)?;
        let edit = document.set_chart(&at, made);
        edit.map_err(|error| message(&error))
    })
}

fn summary(document: &Document, at: &Selection) -> String {
    let Some(chart) = document.chart(at) else {
        return String::new();
    };
    let text = chart_data::summary(&chart.look);
    match document.image_size(at) {
        Some((width, height)) => format!("{text} ({width} × {height})"),
        None => text,
    }
}
