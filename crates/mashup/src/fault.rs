use std::fmt;
use std::sync::Arc;

use ro_i18n::Language;

use crate::host::{DatabaseRequest, WebRequest};
use crate::value::Value;

/// Таблица, которую прочитают при обращении к ней.
pub(crate) enum Later {
    Database(DatabaseRequest),
    Feed(WebRequest),
}

/// Ошибка M: причина, сообщение и подробности, как в записи `error`.
#[derive(Clone)]
pub struct Fault(Arc<Content>);

struct Content {
    reason: Arc<str>,
    russian: Arc<str>,
    english: Arc<str>,
    detail: Value,
    /// Отмена и превышение лимитов. `try` такие ошибки не перехватывает.
    is_final: bool,
    /// Таблица, которую ещё не читали.
    later: Option<Arc<Later>>,
}

impl Fault {
    pub fn new(reason: &str, russian: impl AsRef<str>, english: impl AsRef<str>) -> Self {
        Self::build(
            reason,
            russian.as_ref(),
            english.as_ref(),
            Value::Null,
            false,
        )
    }

    fn build(reason: &str, russian: &str, english: &str, detail: Value, is_final: bool) -> Self {
        Self(Arc::new(Content {
            reason: reason.into(),
            russian: russian.into(),
            english: english.into(),
            detail,
            is_final,
            later: None,
        }))
    }

    /// Ячейка с таблицей базы данных. Читается при обращении к полю, а до
    /// этого ведёт себя как ошибка с объяснением.
    pub(crate) fn postponed(request: Later) -> Self {
        Self(Arc::new(Content {
            reason: "DataSource.Error".into(),
            russian: "таблица базы ещё не прочитана, обратитесь к ней через [Data]".into(),
            english: "the database table is not read yet, access it through [Data]".into(),
            detail: Value::Null,
            is_final: false,
            later: Some(Arc::new(request)),
        }))
    }

    /// Не ошибка, а таблица базы, до которой запрос ещё не дошёл.
    pub fn is_postponed(&self) -> bool {
        self.0.later.is_some()
    }

    pub(crate) fn later(&self) -> Option<&Arc<Later>> {
        self.0.later.as_ref()
    }

    /// Ошибка вычисления: неверный тип, нет поля, лишний аргумент.
    pub fn expression(russian: impl AsRef<str>, english: impl AsRef<str>) -> Self {
        Self::new("Expression.Error", russian, english)
    }

    /// Ошибка данных: текст не превратился в число.
    pub fn format(russian: impl AsRef<str>, english: impl AsRef<str>) -> Self {
        Self::new("DataFormat.Error", russian, english)
    }

    /// Источник недоступен или не разрешён.
    pub fn source(russian: impl AsRef<str>, english: impl AsRef<str>) -> Self {
        Self::new("DataSource.Error", russian, english)
    }

    pub(crate) fn stop(russian: &str, english: &str) -> Self {
        Self::build("Evaluation.Stopped", russian, english, Value::Null, true)
    }

    pub(crate) fn raised(reason: &str, message: &str, detail: Value) -> Self {
        Self::build(reason, message, message, detail, false)
    }

    pub(crate) fn syntax(at: usize, source: &str, russian: &str, english: &str) -> Self {
        let before = &source[..at.min(source.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Self::new(
            "Expression.SyntaxError",
            format!("строка {line}, знак {column}: {russian}"),
            format!("line {line}, column {column}: {english}"),
        )
    }

    pub(crate) fn with_detail(&self, detail: Value) -> Self {
        Self::build(
            &self.0.reason,
            &self.0.russian,
            &self.0.english,
            detail,
            self.0.is_final,
        )
    }

    pub fn reason(&self) -> &str {
        &self.0.reason
    }

    pub fn message(&self, language: Language) -> &str {
        language.pick(&self.0.russian, &self.0.english)
    }

    pub fn detail(&self) -> &Value {
        &self.0.detail
    }

    pub fn is_final(&self) -> bool {
        self.0.is_final
    }
}

impl fmt::Debug for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.0.reason, self.0.english)
    }
}

impl PartialEq for Fault {
    fn eq(&self, other: &Self) -> bool {
        self.0.reason == other.0.reason && self.0.english == other.0.english
    }
}
