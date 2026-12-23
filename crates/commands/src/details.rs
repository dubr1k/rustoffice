//! Сведения о файле и скрытые данные. Они есть у документов всех видов,
//! поэтому правятся одинаково.

use ro_i18n::{Language, Phrase, tr};
use ro_inspection::{Trace, properties, rest};
use ro_properties::{Properties, Property};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, ErrorCode};

/// Знаков в одном значении обзора. Длиннее бывает только описание.
const MAX_VALUE: usize = 500;
/// Свойств пользователя в обзоре.
const MAX_CUSTOM: usize = 50;

/// Новые значения свойств. Пустая строка убирает свойство.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub company: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_author: Option<String>,
}

impl PropertyEdit {
    fn values(&self) -> impl Iterator<Item = (Property, &str)> {
        let all = [
            (Property::Title, &self.title),
            (Property::Subject, &self.subject),
            (Property::Author, &self.author),
            (Property::Keywords, &self.keywords),
            (Property::Description, &self.description),
            (Property::Category, &self.category),
            (Property::Manager, &self.manager),
            (Property::Company, &self.company),
            (Property::LastAuthor, &self.last_author),
        ];
        let given = all.into_iter();
        given.filter_map(|(property, value)| Some((property, value.as_deref()?)))
    }
}

/// Выполняет правку, если она относится к файлу целиком.
pub(crate) fn edit<M: Surface>(
    scratch: &mut Scratch<M>,
    edit: &Edit,
) -> Option<Result<Vec<Change>, CommandError>>
where
    M::Error: ro_i18n::Localize,
{
    match edit {
        Edit::SetProperties(values) => Some(describe(scratch, values)),
        Edit::RemoveHidden { what } => Some(clean(scratch, what)),
        Edit::SetMacro { .. } | Edit::RenameMacro { .. } | Edit::DeleteMacro { .. } => {
            Some(crate::macros::edit(scratch, edit))
        }
        _ => None,
    }
}

fn describe<M: Surface>(
    scratch: &mut Scratch<M>,
    values: &PropertyEdit,
) -> Result<Vec<Change>, CommandError>
where
    M::Error: ro_i18n::Localize,
{
    let model = scratch.model();
    let mut wanted = model.properties().cloned().unwrap_or_default();
    let mut changes = Vec::new();
    for (property, value) in values.values() {
        if !model.editable().contains(&property) {
            let name = property.id();
            return Err(CommandError::with(ErrorCode::Unsupported, |language| {
                tr!(
                    language,
                    "у документов этого вида нет свойства {name}",
                    "documents of this kind have no {name} property"
                )
            }));
        }
        let before = wanted.get(property).to_owned();
        wanted.set(property, value);
        changes.push(Change {
            at: format!("properties/{}", property.id()),
            before,
            after: wanted.get(property).to_owned(),
            ..Change::default()
        });
    }
    if changes.is_empty() {
        return Err(CommandError::new(
            ErrorCode::InvalidRequest,
            &Phrase::new("не задано ни одного свойства", "no property is given"),
        ));
    }
    let step = model.describe(wanted);
    if !step.operations.is_empty() {
        scratch.commit(step)?;
    }
    Ok(changes)
}

fn clean<M: Surface>(scratch: &mut Scratch<M>, what: &[String]) -> Result<Vec<Change>, CommandError>
where
    M::Error: ro_i18n::Localize,
{
    let known = |id: &String| Trace::ALL.iter().find(|trace| trace.id() == id);
    if let Some(name) = what.iter().find(|id| known(id).is_none()) {
        return Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "неизвестный вид скрытых данных {name:?}",
                "unknown kind of hidden data {name:?}"
            )
        }));
    }
    if what.is_empty() {
        return Err(CommandError::new(
            ErrorCode::InvalidRequest,
            &Phrase::new("не указано, что удалить", "what to remove is not given"),
        ));
    }
    let mut changes = Vec::new();
    // Очередь задаёт не запрос: исправления принимаются раньше остального.
    let chosen = Trace::ALL.iter();
    for trace in chosen.filter(|trace| what.iter().any(|id| id == trace.id())) {
        let before = scratch.model().traces(*trace);
        let step = scratch.model().removal(*trace);
        let step = step.map_err(|error| CommandError::invalid(&error))?;
        if !step.operations.is_empty() {
            scratch.commit(step)?;
        }
        changes.push(Change {
            at: trace.id().to_owned(),
            before: before.to_string(),
            after: scratch.model().traces(*trace).to_string(),
            ..Change::default()
        });
    }
    Ok(changes)
}

/// Сведения о файле для обзора. Пустых значений здесь нет.
pub fn details(document: &ro_documents::OpenDocument) -> Map<String, Value> {
    properties(document).map(listed).unwrap_or_default()
}

/// Подписи файла для агента. Доверие к сертификату не проверяется.
pub fn signatures(
    document: &ro_documents::OpenDocument,
    language: ro_i18n::Language,
) -> Vec<Map<String, Value>> {
    let known = document.signatures().iter().map(|known| {
        let mut output = Map::new();
        output.insert("state".into(), known.state().into());
        output.insert("verdict".into(), known.verdict(language).into());
        let texts = [
            ("field", &known.field),
            ("signer", &known.signer),
            ("organization", &known.organization),
            ("issuer", &known.issuer),
            ("valid_from", &known.valid_from),
            ("valid_until", &known.valid_until),
            ("signed_at", &known.signed_at),
            ("reason", &known.reason),
            ("location", &known.location),
        ];
        for (name, text) in texts {
            if !text.is_empty() {
                let text: String = text.chars().take(MAX_VALUE).collect();
                output.insert(name.into(), text.into());
            }
        }
        for (name, is_on) in [
            ("self_signed", known.is_self_signed),
            ("timestamp", known.is_timestamp),
        ] {
            if is_on {
                output.insert(name.into(), true.into());
            }
        }
        output
    });
    known.collect()
}

fn listed(known: &Properties) -> Map<String, Value> {
    let short = |value: &str| -> Value { value.chars().take(MAX_VALUE).collect::<String>().into() };
    let group = |all: &[(String, String)]| -> Map<String, Value> {
        let all = all.iter().take(MAX_CUSTOM);
        all.map(|(name, value)| (name.clone(), short(value)))
            .collect()
    };
    let mut output = Map::new();
    for (property, value) in known.texts() {
        output.insert(property.id().to_owned(), short(value));
    }
    for (name, value) in [("created", &known.created), ("modified", &known.modified)] {
        if !value.is_empty() {
            output.insert(name.to_owned(), short(value));
        }
    }
    for (name, values) in [("technical", &known.technical), ("custom", &known.custom)] {
        if !values.is_empty() {
            output.insert(name.to_owned(), group(values).into());
        }
    }
    if known.has_thumbnail {
        output.insert("thumbnail".to_owned(), true.into());
    }
    output
}

/// Скрытые данные по видам. Что удалить нельзя, перечислено в `other`.
pub fn hidden(document: &ro_documents::OpenDocument, language: Language) -> Map<String, Value> {
    let found = ro_inspection::findings(document).into_iter();
    let mut output: Map<String, Value> = found
        .map(|finding| (finding.trace.id().to_owned(), finding.count.into()))
        .collect();
    let other = rest(document).into_iter().map(|rest| {
        let name = rest.name.get(language);
        match rest.count {
            Some(count) => format!("{name}: {count}"),
            None => name.to_owned(),
        }
    });
    let other: Vec<String> = other.collect();
    if !other.is_empty() {
        output.insert("other".to_owned(), other.into());
    }
    output
}
