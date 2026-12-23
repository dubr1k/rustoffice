//! Поля формы: адрес `f3` или полное имя поля.

use std::collections::HashSet;

use ro_i18n::{Language, Phrase};
use ro_pdf::{Document, Field, FieldId, FieldKind, FieldOption, Page};
use serde_json::{Value, json};

use super::{message, sides};
use crate::scratch::Scratch;
use crate::{Change, CommandError, FieldValue, Item};

/// Столько вариантов списка показывается сразу.
const SHOWN: usize = 100;

fn kind_name(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text { .. } => "text",
        FieldKind::Check => "checkbox",
        FieldKind::Radio { .. } => "radio",
        FieldKind::Choice { .. } => "choice",
        FieldKind::Button => "button",
        FieldKind::Signature => "signature",
    }
}

/// Поле по номеру вида `f3`.
pub(super) fn numbered<'d>(document: &'d Document, at: &str) -> Option<&'d Field> {
    document.field(FieldId(at.strip_prefix('f')?.parse().ok()?))
}

/// Поле по номеру или имени. Одинаковые имена однозначного адреса не дают.
pub(super) fn find<'d>(document: &'d Document, at: &str) -> Option<&'d Field> {
    if let Some(known) = numbered(document, at) {
        return Some(known);
    }
    let mut named = document.fields.iter().filter(|field| field.name == at);
    let first = named.next()?;
    named.next().is_none().then_some(first)
}

/// Лежит ли поле целиком на этой странице.
pub(super) fn is_on_page(document: &Document, id: FieldId, scope: &str) -> bool {
    let mut places = document.widgets(id).peekable();
    places.peek().is_some() && places.all(|(page, _)| scope == (page + 1).to_string())
}

pub(super) fn describe(document: &Document, field: &Field, language: Language) -> Item {
    let place = document.widgets(field.id).next();
    let (limit, is_multiline) = match field.kind {
        FieldKind::Text {
            limit,
            is_multiline,
        } => (limit, is_multiline),
        _ => (None, false),
    };
    let is_multiple = matches!(
        field.kind,
        FieldKind::Choice {
            is_multiple: true,
            ..
        }
    );
    let can_type = matches!(field.kind, FieldKind::Choice { can_type: true, .. });
    let hint = field.hint.trim();
    let flag = |is_on: bool| is_on.then_some(true);
    let locked = field.locked.map(|reason| reason.get(language));
    Item::new(field.id.to_string(), "field", field.text())
        .with("name", field.name.clone())
        .with("field", kind_name(field.kind))
        .maybe("page", place.map(|(page, _)| page + 1))
        .maybe("rect", place.map(|(_, widget)| sides(&widget.rect)))
        .maybe("hint", (!hint.is_empty()).then(|| hint.to_owned()))
        .maybe("options", options(&field.options))
        .maybe(
            "options_total",
            (field.options.len() > SHOWN).then_some(field.options.len()),
        )
        .maybe("limit", limit)
        .maybe("multiline", flag(is_multiline))
        .maybe("multiple", flag(is_multiple))
        .maybe("own_value", flag(can_type))
        .maybe("required", flag(field.is_required))
        .maybe("locked", locked)
}

fn options(known: &[FieldOption]) -> Option<Value> {
    let list = known.iter().take(SHOWN);
    let list = list.map(|option| match option.value == option.label {
        true => json!(option.value),
        false => json!({"value": option.value, "label": option.label}),
    });
    let list: Vec<Value> = list.collect();
    (!list.is_empty()).then(|| list.into())
}

/// Поля страницы, которых ещё не было.
pub(super) fn visit(
    document: &Document,
    page: &Page,
    language: Language,
    seen: &mut HashSet<FieldId>,
    sink: &mut dyn FnMut(Item) -> bool,
) -> bool {
    page.widgets.iter().all(|widget| {
        if !seen.insert(widget.field) {
            return true;
        }
        let field = document.field(widget.field);
        field.is_none_or(|field| sink(describe(document, field, language)))
    })
}

pub(super) fn fill(
    scratch: &mut Scratch<Document>,
    at: &str,
    value: &FieldValue,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    let field = find(model, at).ok_or_else(|| CommandError::unknown_address(at))?;
    let (id, before) = (field.id, field.text());
    let edit = model.fill_field(id, wanted(field, value)?);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let filled = scratch.model().field(id);
    let place = scratch.model().widgets(id).next();
    Ok(vec![Change {
        at: id.to_string(),
        before,
        after: filled.map(Field::text).unwrap_or_default(),
        rect: place.map(|(_, widget)| sides(&widget.rect)),
        ..Change::default()
    }])
}

fn wanted(field: &Field, value: &FieldValue) -> Result<Vec<String>, CommandError> {
    let is_button = matches!(field.kind, FieldKind::Check | FieldKind::Radio { .. });
    Ok(match value {
        FieldValue::Flag(false) if is_button => Vec::new(),
        FieldValue::Flag(true) if is_button => match field.options.as_slice() {
            [one] => vec![one.value.clone()],
            _ => {
                return Err(CommandError::invalid(&Phrase::new(
                    "у поля несколько состояний: назовите одно из options",
                    "the field has several states: name one of its options",
                )));
            }
        },
        FieldValue::Flag(_) => {
            return Err(CommandError::invalid(&Phrase::new(
                "true и false подходят только флажку",
                "true and false only suit a checkbox",
            )));
        }
        FieldValue::Number(number) => vec![number.to_string()],
        FieldValue::Text(text) => vec![text.clone()],
        FieldValue::Many(list) => list.clone(),
    })
}
