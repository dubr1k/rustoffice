//! Запросы Power Query: правка текста и расчёт.

use ro_i18n::Phrase;
use ro_mashup::{Document, Failure, syntax};

use super::host::{BookHost, readable};
use super::{QueryAccess, QueryGrid, explained, mashup_error};
use crate::{EditError, Query, SheetsTransaction, Workbook};

const NO_NAME: Phrase = Phrase::new("укажите имя запроса", "enter a query name");
const TAKEN: Phrase = Phrase::new(
    "запрос с таким именем уже есть",
    "a query with this name already exists",
);
/// Длиннее имя запроса Excel не принимает.
const MAX_NAME: usize = 80;

/// Ответ запроса вместе с тем, что стоит показать автору.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryRun {
    pub grid: QueryGrid,
    /// Шаги внешнего `let`.
    pub steps: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Workbook {
    pub fn query(&self, name: &str) -> Option<&Query> {
        self.sources
            .queries
            .iter()
            .find(|own| same(&own.name, name))
    }

    /// Создаёт запрос или заменяет текст существующего. Синтаксис проверяется
    /// сразу, имена и данные — при расчёте.
    pub fn set_query(&self, name: &str, text: &str) -> Result<SheetsTransaction, EditError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EditError::Rule(NO_NAME));
        }
        if name.chars().count() > MAX_NAME || name.contains(['"', '.']) {
            return Err(explained(
                format!("имя запроса {name} не подходит"),
                format!("the query name {name} is invalid"),
            ));
        }
        let steps = Document::steps(text).map_err(|fault| mashup_error(&fault))?;
        let query = Query {
            steps,
            name: name.to_owned(),
            text: text.trim().to_owned(),
            attributes: self
                .query(name)
                .map_or_else(String::new, |own| own.attributes.clone()),
        };
        Ok(
            self.change_sources(Phrase::new("Запрос", "Query"), |sources| {
                let place = sources.queries.iter().position(|own| same(&own.name, name));
                match place {
                    Some(at) => sources.queries[at] = query,
                    None => sources.queries.push(query),
                }
            }),
        )
    }

    /// Переименовывает запрос. Текст других запросов не переписывается.
    pub fn rename_query(&self, name: &str, new: &str) -> Result<SheetsTransaction, EditError> {
        let old = self.known_query(name)?.name.clone();
        let new = new.trim();
        if new.is_empty() {
            return Err(EditError::Rule(NO_NAME));
        }
        if !same(&old, new) && self.query(new).is_some() {
            return Err(EditError::Rule(TAKEN));
        }
        let users = self.users(&old);
        if !users.is_empty() {
            return Err(explained(
                format!("на запрос ссылаются: {}", users.join(", ")),
                format!("the query is used by: {}", users.join(", ")),
            ));
        }
        Ok(self.change_sources(
            Phrase::new("Имя запроса", "Query name"),
            |sources| {
                for own in &mut sources.queries {
                    if own.name == old {
                        new.clone_into(&mut own.name);
                    }
                }
                for load in &mut sources.loads {
                    if load.query == old {
                        new.clone_into(&mut load.query);
                    }
                }
            },
        ))
    }

    /// Удаляет запрос. Загруженная таблица остаётся на листе.
    pub fn remove_query(&self, name: &str) -> Result<SheetsTransaction, EditError> {
        let name = self.known_query(name)?.name.clone();
        let users = self.users(&name);
        if !users.is_empty() {
            return Err(explained(
                format!("на запрос ссылаются: {}", users.join(", ")),
                format!("the query is used by: {}", users.join(", ")),
            ));
        }
        Ok(self.change_sources(
            Phrase::new("Удаление запроса", "Remove query"),
            |sources| {
                sources.queries.retain(|own| own.name != name);
                sources.loads.retain(|own| own.query != name);
            },
        ))
    }

    /// Запросы и таблицы модели, в которых встречается имя.
    fn users(&self, name: &str) -> Vec<String> {
        let (plain, quoted) = (syntax::quote_name(name), format!("#\"{name}\""));
        let mentions = |text: &str| {
            text.match_indices(&*plain).any(|(at, found)| {
                let edge = |letter: Option<char>| {
                    !letter.is_some_and(|own| own.is_alphanumeric() || matches!(own, '_' | '.'))
                };
                edge(text[..at].chars().next_back())
                    && edge(text[at + found.len()..].chars().next())
            }) || text.contains(&quoted)
        };
        let queries = self.sources.queries.iter();
        let queries = queries
            .filter(|own| own.name != name && mentions(&own.text))
            .map(|own| own.name.clone());
        let tables = self.sources.definition.tables.iter();
        let tables = tables
            .filter(|own| matches!(&own.source, ro_model::TableSource::Query(own) if own == name))
            .map(|own| own.name.clone());
        queries.chain(tables).collect()
    }

    pub(super) fn known_query(&self, name: &str) -> Result<&Query, EditError> {
        self.query(name).ok_or_else(|| {
            explained(
                format!("запрос {name} не найден"),
                format!("the query {name} was not found"),
            )
        })
    }

    /// Текст запроса, который читает таблицу или имя книги.
    pub fn query_over(&self, source: &str) -> Result<String, EditError> {
        if !readable(self).contains(source) {
            return Err(explained(
                format!("таблица или имя {source} не найдены"),
                format!("the table or name {source} was not found"),
            ));
        }
        let step = self.book.environment.language.pick("Источник", "Source");
        Ok(format!(
            "let\n    {step} = Excel.CurrentWorkbook(){{[Name=\"{}\"]}}[Content]\nin\n    {step}",
            source.replace('"', "\"\"")
        ))
    }

    /// Вычисляет запрос целиком или до указанного шага. Книга не меняется.
    pub fn run_query(
        &self,
        name: &str,
        step: Option<&str>,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<QueryRun, EditError> {
        let query = self.known_query(name)?;
        let value = self.evaluated(&query.name, step, access, stop)?;
        let grid = QueryGrid::from_query(
            &value.into_table(),
            self.book.environment.language,
            self.book.settings.date_1904,
        )?;
        Ok(QueryRun {
            grid,
            steps: query.steps.clone(),
        })
    }

    /// Проверяет текст, которого в книге ещё нет: черновик в окне правки.
    pub fn try_query(
        &self,
        name: &str,
        text: &str,
        step: Option<&str>,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<QueryRun, EditError> {
        let mut draft = self.clone();
        for operation in self.set_query(name, text)?.operations {
            if let crate::Operation::SetSources(sources) = operation {
                draft.sources = sources;
            }
        }
        draft.run_query(name, step, access, stop)
    }

    pub(super) fn evaluated(
        &self,
        name: &str,
        step: Option<&str>,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<ro_mashup::Value, EditError> {
        let mut document = Document::new(self.book.environment.language);
        for own in &self.sources.queries {
            document.add(&own.name, &own.text);
        }
        let host = BookHost::new(self, access);
        let result = match step {
            Some(step) => document.evaluate_step(name, step, &host, stop),
            None => document.evaluate(name, &host, stop),
        };
        result.map_err(|failure| failed(name, &failure))
    }
}

fn failed(name: &str, failure: &Failure) -> EditError {
    use ro_i18n::Language::{English, Russian};
    let fault = &failure.fault;
    if fault.is_final() && fault.reason() == "Evaluation.Stopped" {
        return mashup_error(fault);
    }
    match &failure.step {
        Some(step) => explained(
            format!("{name}, шаг «{step}»: {}", fault.message(Russian)),
            format!("{name}, step \"{step}\": {}", fault.message(English)),
        ),
        None => explained(
            format!("{name}: {}", fault.message(Russian)),
            format!("{name}: {}", fault.message(English)),
        ),
    }
}
