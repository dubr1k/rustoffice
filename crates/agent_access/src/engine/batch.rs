//! Пакет: несколько копий с зависимостями.

use std::collections::{HashMap, HashSet};

use ro_commands::{Edit, ErrorCode, items};
use ro_i18n::{Phrase, tr};
use serde_json::Value;

use super::change::check_schema;
use super::source::expect_revision;
use super::{Call, Engine, Event, Scope};
use crate::Failure;
use crate::contract::{
    ApplyResult, BatchItem, BatchRequest, BatchResult, ErrorReport, ItemResult, ItemStatus,
};

const MAX_ITEMS: usize = 500;

impl Engine {
    pub(super) fn batch(
        &self,
        request: &BatchRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<BatchResult, Failure> {
        check_schema(request.schema.as_deref())?;
        check_order(&request.items)?;
        let total = request.items.len();
        let mut done: HashMap<&str, ApplyResult> = HashMap::new();
        let mut output: Vec<ItemResult> = Vec::with_capacity(total);
        for (index, item) in request.items.iter().enumerate() {
            (call.report)(Event::Step {
                done: index,
                total,
                name: &item.id,
            });
            let outcome = self.item(item, &done, request, scope, call);
            let (status, result, error) = match outcome {
                Ok(result) => {
                    done.insert(&item.id, result.clone());
                    (ItemStatus::Done, Some(result), None)
                }
                Err(Refusal::Skipped(failure)) => (ItemStatus::Skipped, None, Some(failure)),
                Err(Refusal::Failed(failure)) if failure.code == ErrorCode::Cancelled => {
                    (ItemStatus::Cancelled, None, Some(failure))
                }
                Err(Refusal::Failed(failure)) => (ItemStatus::Failed, None, Some(failure)),
            };
            let result = ItemResult {
                id: item.id.clone(),
                status,
                result,
                error: error.map(|failure| ErrorReport::new(&failure, scope.language)),
            };
            (call.report)(Event::Item(&result));
            output.push(result);
        }
        Ok(BatchResult {
            ok: output.iter().all(|item| item.status == ItemStatus::Done),
            items: output,
        })
    }

    fn item(
        &self,
        item: &BatchItem,
        done: &HashMap<&str, ApplyResult>,
        request: &BatchRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<ApplyResult, Refusal> {
        // После отмены оставшиеся задания получают статус, а не исчезают.
        call.cancel.check().map_err(Failure::from)?;
        if let Some(id) = needs(item).find(|id| !done.contains_key(id)) {
            return Err(Refusal::Skipped(Failure::with(
                ErrorCode::Partial,
                |language| {
                    tr!(
                        language,
                        "не выполнено задание {id}, от которого зависит это",
                        "item {id}, which this one depends on, is not done"
                    )
                },
            )));
        }
        let mut change = item.change(request.language.clone());
        let mut known = Vec::new();
        for (mark, source) in item.values.iter().flatten() {
            let saved = &done[source.item.as_str()];
            let copy = self.view(&saved.path, scope)?;
            // Между заданиями копию могли изменить. Подставляем только проверенный итог.
            expect_revision(Some(&saved.revision), &copy.revision, || {
                vec![source.at.clone()]
            })?;
            let found =
                items(&copy.document, Some(&source.at), scope.language).map_err(Failure::from)?;
            let [found] = &found[..] else {
                return Err(Refusal::Failed(Failure::invalid(
                    "значение берётся из одной заполненной ячейки или одного объекта",
                    "a value comes from one filled cell or one object",
                )));
            };
            known.push((mark.as_str(), found.text.clone()));
        }
        if !known.is_empty() {
            change.edits = substitute(&change.edits, &known)?;
            let expected = change.expect.iter_mut().flatten();
            expected.for_each(|text| *text = replace_marks(text, &known));
        }
        Ok(self.apply(&change, scope, call)?)
    }
}

enum Refusal {
    Failed(Failure),
    Skipped(Failure),
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// Задания, без которых это выполнять нельзя.
fn needs(item: &BatchItem) -> impl Iterator<Item = &str> {
    let values = item.values.iter().flat_map(|values| values.values());
    let listed = item.after.iter().flatten().map(String::as_str);
    listed.chain(values.map(|source| source.item.as_str()))
}

/// Номера уникальны, а зависимости стоят выше: так циклов не бывает.
fn check_order(items: &[BatchItem]) -> Result<(), Failure> {
    if items.is_empty() || items.len() > MAX_ITEMS {
        return Err(Failure::invalid(
            "в пакете от 1 до 500 заданий",
            "a batch holds 1 to 500 items",
        ));
    }
    let mut known = HashSet::new();
    for item in items {
        if let Some(id) = needs(item).find(|id| !known.contains(id)) {
            return Err(Failure::with(ErrorCode::InvalidRequest, |language| {
                tr!(
                    language,
                    "задания {id} нет выше по списку",
                    "there is no item {id} earlier in the list"
                )
            }));
        }
        if item
            .values
            .iter()
            .flat_map(|values| values.keys())
            .any(String::is_empty)
        {
            return Err(Failure::invalid("метка пуста", "the mark is empty"));
        }
        if item.id.is_empty() || !known.insert(item.id.as_str()) {
            return Err(Failure::invalid(
                "номера заданий должны различаться",
                "item ids must be unique",
            ));
        }
    }
    Ok(())
}

fn replace_marks(text: &str, known: &[(&str, String)]) -> String {
    let start = text.to_owned();
    known
        .iter()
        .fold(start, |text, (mark, value)| text.replace(mark, value))
}

/// Подставляет значения в строки операций, кроме имени самой операции.
fn substitute(edits: &[Edit], known: &[(&str, String)]) -> Result<Vec<Edit>, Failure> {
    fn visit(value: &mut Value, known: &[(&str, String)]) {
        match value {
            Value::String(text) => *text = replace_marks(text, known),
            Value::Array(items) => items.iter_mut().for_each(|item| visit(item, known)),
            Value::Object(fields) => {
                let fields = fields.iter_mut().filter(|(name, _)| *name != "op");
                fields.for_each(|(_, value)| visit(value, known));
            }
            _ => {}
        }
    }
    let mut value = serde_json::to_value(edits).unwrap_or_default();
    visit(&mut value, known);
    serde_json::from_value(value).map_err(|_| {
        Failure::new(
            ErrorCode::InvalidRequest,
            &Phrase::new(
                "подставленное значение не подходит операции",
                "the substituted value does not fit the operation",
            ),
        )
    })
}
