//! Договор с поставщиком модели.

use std::sync::Arc;

use ro_i18n::{Language, Localize, localized_error, tr};
use ro_tasks::Cancel;
use serde_json::Value;

/// Запрос целиком. Кроме этих полей, поставщик ничего не передаёт.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    /// Правила ответа.
    pub system: String,
    /// Задание пользователя и фрагмент документа.
    pub user: String,
    /// JSON Schema ответа.
    pub schema: Value,
}

/// Кому уйдёт запрос.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    pub host: String,
    pub model: String,
    /// Служба на этом же компьютере.
    pub is_local: bool,
}

pub trait Provider: Send + Sync {
    fn recipient(&self) -> Recipient;

    /// Отправляет запрос и ждёт полный ответ. Вызывается в фоновом потоке.
    /// После отмены соединение закрывается, а не ждёт ответа.
    fn ask(&self, prompt: &Prompt, cancel: &Cancel) -> Result<String, ProviderError>;
}

impl<T: Provider + ?Sized> Provider for Arc<T> {
    fn recipient(&self) -> Recipient {
        (**self).recipient()
    }

    fn ask(&self, prompt: &Prompt, cancel: &Cancel) -> Result<String, ProviderError> {
        (**self).ask(prompt, cancel)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    InvalidAddress(String),
    /// Локальной службе нужен адрес этого компьютера.
    NotLocal(String),
    /// Внешний адрес без шифрования.
    NotSecure(String),
    NoModel,
    NoKey,
    InvalidKey,
    Unreachable {
        host: String,
        reason: String,
    },
    Rejected {
        status: u16,
        message: String,
    },
    Timeout,
    Cancelled,
    /// Ответ превысил предел.
    TooLarge,
    /// Модель не уложилась в отведённую длину.
    Truncated,
    /// Модель отказалась отвечать.
    Refused,
    /// Служба ответила не по протоколу.
    Unexpected,
}

impl Localize for ProviderError {
    fn localize(&self, language: Language) -> String {
        let plain = |russian: &str, english: &str| language.pick(russian, english).to_owned();
        match self {
            Self::InvalidAddress(address) => tr!(
                language,
                "адрес «{address}» записан неверно",
                "the address \"{address}\" is not valid"
            ),
            Self::NotLocal(host) => tr!(
                language,
                "«{host}» не на этом компьютере, такую службу подключают как внешнюю",
                "\"{host}\" is not on this computer, connect it as an external service"
            ),
            Self::NotSecure(host) => tr!(
                language,
                "внешней службе {host} нужен адрес https",
                "the external service {host} needs an https address"
            ),
            Self::NoModel => plain("модель не выбрана", "no model is chosen"),
            Self::NoKey => plain(
                "внешней службе нужен ключ доступа",
                "the external service needs an access key",
            ),
            Self::InvalidKey => plain(
                "ключ содержит недопустимые знаки",
                "the key contains characters that are not allowed",
            ),
            Self::Unreachable { host, reason } => tr!(
                language,
                "нет связи с {host}: {reason}",
                "cannot reach {host}: {reason}"
            ),
            Self::Rejected { status, message } if message.is_empty() => tr!(
                language,
                "служба ответила ошибкой {status}",
                "the service answered with error {status}"
            ),
            Self::Rejected { status, message } => tr!(
                language,
                "служба ответила ошибкой {status}: {message}",
                "the service answered with error {status}: {message}"
            ),
            Self::Timeout => plain(
                "модель не ответила вовремя",
                "the model did not answer in time",
            ),
            Self::Cancelled => plain("запрос остановлен", "the request was stopped"),
            Self::TooLarge => plain("ответ слишком большой", "the answer is too large"),
            Self::Truncated => plain(
                "ответ оборвался на пределе длины, выделите меньше",
                "the answer was cut off at the length limit, select less",
            ),
            Self::Refused => plain("модель отказалась отвечать", "the model refused to answer"),
            Self::Unexpected => plain(
                "служба ответила не так, как ожидалось",
                "the service sent an unexpected answer",
            ),
        }
    }
}

localized_error!(ProviderError);
