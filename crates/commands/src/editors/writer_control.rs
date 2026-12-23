//! Элементы управления DOCX для CLI и MCP. Адрес списка — `controls`, одного
//! элемента — `control:1`, его тег или название.

use ro_i18n::Phrase;
use ro_writer::{
    Choice, Control, ControlKind, ControlSort, ControlValue, Document, Paragraph, PlacedControl,
    Position, Selection,
};

use super::message;
use super::writer::{part, single};
use super::writer_field::spread;
use crate::scratch::Scratch;
use crate::{Change, CommandError, ControlFields, ControlType, FieldValue, Item};

const ALL: &str = "controls";
const ONE: &str = "control:";

fn address(id: u32) -> String {
    format!("{ONE}{}", u64::from(id) + 1)
}

/// Адреса элементов абзаца. `None`, если их нет.
pub(super) fn addresses(paragraph: &Paragraph) -> Option<Vec<String>> {
    let runs = paragraph.content.runs().iter();
    let mut output: Vec<String> = runs
        .filter_map(|run| run.format.control.as_ref())
        .map(|control| address(control.id))
        .collect();
    output.dedup();
    (!output.is_empty()).then_some(output)
}

/// Номер элемента в адресе. `None` — это адрес не элемента.
pub(super) fn number(at: &str) -> Option<u32> {
    let number: u32 = at.strip_prefix(ONE)?.parse().ok()?;
    number.checked_sub(1)
}

/// Элементы по адресу, тегу или названию. Один тег бывает у нескольких.
fn named(document: &Document, at: &str) -> Result<Vec<PlacedControl>, CommandError> {
    let mut all = document.controls();
    let id = number(at);
    let is_tagged = all.iter().any(|own| own.control.tag == at);
    all.retain(|own| match id {
        Some(id) => own.control.id == id,
        None if is_tagged => own.control.tag == at,
        None => !at.is_empty() && own.control.title == at,
    });
    // Повторы одного номера заполняются вместе.
    let mut seen = Vec::new();
    all.retain(|own| {
        let is_new = !seen.contains(&own.control.id);
        seen.push(own.control.id);
        is_new
    });
    match all.is_empty() {
        true => Err(CommandError::unknown_address(at)),
        false => Ok(all),
    }
}

/// Элементы для `read`. `None` — это адрес не элемента.
pub(super) fn select(
    document: &Document,
    at: &str,
) -> Option<Result<Vec<PlacedControl>, CommandError>> {
    if at == ALL {
        return Some(Ok(document.controls()));
    }
    at.starts_with(ONE).then(|| named(document, at))
}

fn kind_name(kind: &ControlKind) -> &'static str {
    match kind {
        ControlKind::Text => "text",
        ControlKind::Rich => "rich",
        ControlKind::Check(_) => "check",
        ControlKind::List { is_open: false, .. } => "list",
        ControlKind::List { is_open: true, .. } => "combo",
        ControlKind::Date(_) => "date",
    }
}

pub(super) fn describe(own: &PlacedControl) -> Item {
    let control = &own.control;
    let text = |text: &String| (!text.is_empty()).then(|| text.clone());
    let shown = match own.is_empty() {
        true => String::new(),
        false => own.text.clone(),
    };
    let (mut checked, mut items, mut format, mut day) = (None, None, None, None);
    match &control.kind {
        ControlKind::Check(own) => checked = Some(own.is_on),
        ControlKind::List { items: all, .. } => {
            let all = all.iter().map(|item| item.text.clone());
            items = Some(all.collect::<Vec<_>>());
        }
        ControlKind::Date(own) => {
            format = Some(own.pattern.clone());
            day.clone_from(&own.day);
        }
        ControlKind::Rich | ControlKind::Text => {}
    }
    let prompt = control.prompt.clone().filter(|_| own.is_empty());
    Item::new(address(control.id), "control", shown)
        .maybe("control", Some(kind_name(&control.kind)))
        .maybe("title", text(&control.title))
        .maybe("tag", text(&control.tag))
        .maybe("paragraph", Some(own.paragraph.to_string()))
        .maybe("prompt", prompt)
        .maybe("checked", checked)
        .maybe("items", items)
        .maybe("date_format", format)
        .maybe("date", day)
        .maybe("locked", control.is_locked.then_some(true))
}

fn kind(wanted: ControlType) -> ControlKind {
    let sort = match wanted {
        ControlType::Text => ControlSort::Text,
        ControlType::Rich => ControlSort::Rich,
        ControlType::Check => ControlSort::Check,
        ControlType::List => ControlSort::List,
        ControlType::Combo => ControlSort::Combo,
        ControlType::Date => ControlSort::Date,
    };
    sort.kind()
}

/// Переносит указанные поля в элемент.
fn configure(control: &mut Control, fields: &ControlFields) -> Result<(), CommandError> {
    if let Some(title) = &fields.title {
        control.title = title.trim().to_owned();
    }
    if let Some(tag) = &fields.tag {
        control.tag = tag.trim().to_owned();
    }
    if let Some(prompt) = &fields.prompt {
        control.prompt = Some(prompt.trim().to_owned()).filter(|own| !own.is_empty());
    }
    match (&mut control.kind, &fields.items) {
        (_, None) => {}
        (ControlKind::List { items, .. }, Some(wanted)) => {
            // Прежние строки сохраняют значения для программ.
            let known = std::mem::take(items);
            let wanted = wanted.iter().map(|text| {
                let same = known.iter().find(|item| item.text == text.trim());
                same.cloned().unwrap_or_else(|| Choice::new(text.trim()))
            });
            *items = wanted.collect();
        }
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "строки есть только у списка",
                "only a list has items",
            )));
        }
    }
    match (&mut control.kind, &fields.date_format) {
        (_, None) => {}
        (ControlKind::Date(own), Some(pattern)) => own.pattern.clone_from(pattern),
        _ => {
            return Err(CommandError::invalid(&Phrase::new(
                "образец есть только у даты",
                "only a date has a format",
            )));
        }
    }
    Ok(())
}

/// Ставит элемент на место найденного текста или в конец абзаца.
pub(super) fn insert(
    scratch: &mut Scratch<Document>,
    fields: &ControlFields,
) -> Result<Vec<Change>, CommandError> {
    let id = single(scratch.model(), &fields.at)?;
    let range = part(scratch.model(), id, fields.find.as_deref())?;
    let mut control = Control {
        kind: kind(fields.control.unwrap_or(ControlType::Text)),
        ..Control::default()
    };
    configure(&mut control, fields)?;
    let mut changes = Vec::new();
    let start = match fields.find {
        Some(_) => {
            let edit = scratch.model().replace_range(id, range.clone(), "");
            changes = spread(scratch, edit.map_err(|error| message(&error))?)?;
            range.start
        }
        None => range.end,
    };
    let place = Selection::caret(Position::new(id, start));
    let edit = scratch.model().insert_control(&place, &control);
    let added = spread(scratch, edit.map_err(|error| message(&error))?)?;
    // Промежуточный вид абзаца читателю не нужен.
    match (changes.pop(), added.into_iter().next()) {
        (Some(first), Some(last)) => Ok(vec![Change {
            before: first.before,
            ..last
        }]),
        (_, last) => Ok(last.into_iter().collect()),
    }
}

pub(super) fn set(
    scratch: &mut Scratch<Document>,
    fields: &ControlFields,
) -> Result<Vec<Change>, CommandError> {
    if fields.find.is_some() || fields.control.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "вид и место элемента не меняются",
            "the kind and place of a control cannot change",
        )));
    }
    let mut changes = Vec::new();
    for own in named(scratch.model(), &fields.at)? {
        let mut control = (*own.control).clone();
        configure(&mut control, fields)?;
        let edit = scratch.model().change_control(&control);
        spread(scratch, edit.map_err(|error| message(&error))?)?;
        let language = scratch.model().surroundings.language;
        let after = PlacedControl {
            control: control.into(),
            ..own.clone()
        };
        changes.push(Change {
            at: address(own.control.id),
            before: own.name(language),
            after: after.name(language),
            ..Change::default()
        });
    }
    Ok(changes)
}

pub(super) fn fill(
    scratch: &mut Scratch<Document>,
    at: &str,
    value: &FieldValue,
) -> Result<Vec<Change>, CommandError> {
    let value = match value {
        FieldValue::Flag(is_on) => ControlValue::Check(*is_on),
        FieldValue::Number(number) => ControlValue::Text(number.to_string()),
        FieldValue::Text(text) if text.trim().is_empty() => ControlValue::Empty,
        FieldValue::Text(text) => ControlValue::Text(text.clone()),
        FieldValue::Many(_) => {
            return Err(CommandError::invalid(&Phrase::new(
                "элемент управления принимает одно значение",
                "a content control takes one value",
            )));
        }
    };
    let mut changes = Vec::new();
    for own in named(scratch.model(), at)? {
        let id = own.control.id;
        let edit = scratch.model().fill_control(id, &value);
        spread(scratch, edit.map_err(|error| message(&error))?)?;
        let after = scratch.model().controls().into_iter();
        let after = after.into_iter().find(|own| own.control.id == id);
        changes.push(Change {
            at: address(id),
            before: own.text,
            after: after.map(|own| own.text).unwrap_or_default(),
            ..Change::default()
        });
    }
    Ok(changes)
}

/// Снимает элемент, заполненный текст остаётся.
pub(super) fn remove(
    scratch: &mut Scratch<Document>,
    id: u32,
) -> Result<Vec<Change>, CommandError> {
    let edit = scratch.model().remove_control(id);
    let edit = edit.map_err(|error| message(&error))?;
    let known = scratch.model().controls();
    let known = known.into_iter().find(|own| own.control.id == id);
    let language = scratch.model().surroundings.language;
    spread(scratch, edit)?;
    Ok(vec![Change {
        at: address(id),
        before: known.map(|own| own.name(language)).unwrap_or_default(),
        ..Change::default()
    }])
}
