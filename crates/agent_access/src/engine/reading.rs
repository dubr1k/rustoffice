//! Обзор, чтение и поиск.

use ro_commands::{Item, details, hidden, macros, overview, search_text, signatures, warnings};
use ro_documents::OpenDocument;
use serde_json::{Map, Value};

use super::portion::{Portion, limit, reserve_cursor, size};
use super::source::expect_revision;
use super::{Engine, Scope};
use crate::Failure;
use crate::contract::{
    InspectRequest, InspectResult, Match, ReadRequest, ReadResult, SearchRequest, SearchResult,
};
use crate::cursor::Cursor;

/// Структура в обзоре. Остальное агент прочитает по адресам.
const OUTLINE_BYTES: usize = 16 * 1024;
/// Перечень модулей в обзоре.
const MACROS_BYTES: usize = 8 * 1024;

impl Engine {
    pub(super) fn inspect(
        &self,
        request: &InspectRequest,
        scope: Scope,
    ) -> Result<InspectResult, Failure> {
        let view = self.view(&request.path, scope)?;
        let document: &OpenDocument = &view.document;
        let overview = overview(document, scope.language);
        let (outline, is_cut) = fitting(overview.outline, OUTLINE_BYTES);
        let (macros, is_macros_cut) = fitting(macros(document), MACROS_BYTES);
        let signatures = signatures(document, scope.language);
        let traits = document.source_traits();
        let mut warnings = warnings(document, scope.language);
        if let Some(reason) = document.read_only() {
            warnings.insert(0, reason.get(scope.language).to_owned());
        }
        Ok(InspectResult {
            path: view.path.to_string_lossy().into_owned(),
            kind: document.kind().id().to_owned(),
            revision: view.revision.to_string(),
            size: view.size,
            counts: overview.counts,
            outline_truncated: is_cut || is_macros_cut,
            outline,
            properties: details(document),
            hidden: hidden(document, scope.language),
            read_only: document.read_only().is_some(),
            has_macros: traits.has_macros || document.macros().is_some(),
            macros: (!macros.is_empty()).then_some(macros),
            is_signed: traits.is_signed,
            signatures: (!signatures.is_empty()).then_some(signatures),
            project: self.papers(&view, scope),
            external_links: traits.external_targets.len(),
            warnings,
        })
    }

    pub(super) fn read(&self, request: &ReadRequest, scope: Scope) -> Result<ReadResult, Failure> {
        let bytes = limit(request.max_bytes)?;
        let view = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &view.revision, || {
            request.at.clone().into_iter().collect()
        })?;
        let fields = request.fields.as_deref();
        let at = request.at.as_deref();
        let listed = fields.unwrap_or_default().join("\n");
        let query = [
            "read",
            at.unwrap_or_default(),
            &listed,
            scope.language.tag(),
        ];
        let start = Cursor::resume(request.cursor.as_deref(), &view.revision, &query)?;
        let mut answer = ReadResult {
            path: view.path.to_string_lossy().into_owned(),
            revision: view.revision.to_string(),
            truncated: true,
            next_cursor: Some(reserve_cursor(&view.revision, &query)),
            items: Vec::new(),
        };
        let mut portion = Portion::new(start, bytes, &answer)?;
        ro_commands::read(&view.document, at, scope.language, &mut |item| {
            portion.push(|offset, space| part(item, fields, offset, space))
        })?;
        (answer.items, answer.next_cursor) = portion.finish(&view.revision, &query)?;
        answer.truncated = answer.next_cursor.is_some();
        Ok(answer)
    }

    pub(super) fn search(
        &self,
        request: &SearchRequest,
        scope: Scope,
    ) -> Result<SearchResult, Failure> {
        let bytes = limit(request.max_bytes)?;
        if request.query.trim().is_empty() {
            return Err(Failure::invalid("искомый текст пуст", "the query is empty"));
        }
        let view = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &view.revision, Vec::new)?;
        let at = request.at.as_deref();
        let query = [
            "search",
            at.unwrap_or_default(),
            &request.query,
            scope.language.tag(),
        ];
        let start = Cursor::resume(request.cursor.as_deref(), &view.revision, &query)?;
        let mut answer = SearchResult {
            path: view.path.to_string_lossy().into_owned(),
            revision: view.revision.to_string(),
            truncated: true,
            next_cursor: Some(reserve_cursor(&view.revision, &query)),
            matches: Vec::new(),
        };
        let mut portion = Portion::new(start, bytes, &answer)?;
        ro_commands::read(&view.document, at, scope.language, &mut |item| {
            // Формула ищется наравне с показанным текстом.
            let formula = item.details.get("formula").and_then(Value::as_str);
            let found = search_text(&item.text, &request.query)
                .or_else(|| search_text(formula?, &request.query));
            let Some((_, context)) = found else {
                return true;
            };
            portion.push(|_, _| {
                let found = Match {
                    at: item.at,
                    kind: item.kind.into_owned(),
                    context,
                };
                (found, None)
            })
        })?;
        (answer.matches, answer.next_cursor) = portion.finish(&view.revision, &query)?;
        answer.truncated = answer.next_cursor.is_some();
        Ok(answer)
    }
}

/// Первые части, которые входят в предел, и не осталось ли других.
fn fitting(items: Vec<Item>, mut left: usize) -> (Vec<Item>, bool) {
    let total = items.len();
    let kept: Vec<Item> = items
        .into_iter()
        .take_while(|item| {
            let size = item.weight();
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .collect();
    let is_cut = kept.len() < total;
    (kept, is_cut)
}

/// Выбирает поля и при необходимости делит текст по границам символов.
/// Остальные свойства передаются целиком в первой части.
fn part(
    mut item: Item,
    fields: Option<&[String]>,
    offset: usize,
    space: usize,
) -> (Map<String, Value>, Option<usize>) {
    let text = std::mem::take(&mut item.text);
    let Ok(Value::Object(mut output)) = serde_json::to_value(item) else {
        return (Map::new(), None);
    };
    if let Some(fields) = fields {
        output.retain(|name, _| name == "at" || fields.contains(name));
    }
    if !output.contains_key("text") {
        return (output, None);
    }
    if offset == 0 {
        let room = space.saturating_sub(size(&output));
        if prefix(&text, room).len() == text.len() {
            output.insert("text".into(), text.into());
            return (output, None);
        }
    } else {
        output.retain(|name, _| matches!(name.as_str(), "at" | "text"));
    }

    output.insert("part_from".into(), offset.into());
    let room = space.saturating_sub(size(&output));
    let rest = text
        .char_indices()
        .nth(offset)
        .map_or("", |(at, _)| &text[at..]);
    let kept = prefix(rest, room);
    let next = (kept.len() < rest.len()).then(|| offset + kept.chars().count());
    output.insert("text".into(), kept.into());
    (output, next)
}

/// Сколько текста войдёт в строку компактного JSON с учётом экранирования.
/// Внешние кавычки уже учтены в размере объекта с пустой строкой.
fn prefix(text: &str, mut room: usize) -> &str {
    for (at, ch) in text.char_indices() {
        let bytes = match ch {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            '\0'..='\u{1f}' => 6,
            ch => ch.len_utf8(),
        };
        let Some(left) = room.checked_sub(bytes) else {
            return &text[..at];
        };
        room = left;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_prefix_matches_the_json_encoder() {
        let sample = (0..=127)
            .map(char::from)
            .chain("Я🙂".chars())
            .collect::<String>();
        for (at, ch) in sample.char_indices() {
            let expected = &sample[..at + ch.len_utf8()];
            let bytes = size(&expected) - 2;
            assert_eq!(prefix(&sample, bytes), expected);
            assert_eq!(prefix(&sample, bytes - 1), &sample[..at]);
        }
    }
}
