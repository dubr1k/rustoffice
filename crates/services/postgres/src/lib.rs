//! Чтение из PostgreSQL по протоколу версии 3.
//!
//! Текст запроса приходит из документа, поэтому сеанс открывается только для
//! чтения, выполняется одна инструкция, и она обязана быть выборкой. Пароль
//! без шифрования открытым текстом не отправляется.

mod auth;
mod session;
mod stream;
mod values;

use std::fmt;

pub use session::read;
pub use values::{Column, Datum, Day, Kind};

/// Куда и от чьего имени подключаться.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    /// Пользователь согласился на соединение без шифрования. На этом
    /// компьютере согласие не нужно.
    pub allows_plain: bool,
}

/// Пароль в отладочный вывод не попадает.
impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}/{}", self.host, self.port, self.database)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Сколько байтов ответа можно держать в памяти.
    pub bytes: usize,
    pub seconds: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 256 << 20,
            seconds: 600,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Option<Datum>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Сервер не принял имя или пароль.
    Refused(String),
    /// Сервер не умеет шифровать, а согласия на это нет.
    Plain,
    /// Сертификат не подошёл или шифрование не началось.
    Encryption(String),
    Network(String),
    /// Ошибка в запросе: код SQLSTATE и текст сервера.
    Server(String, String),
    /// Инструкция не читает данные.
    NotSelect,
    TooLarge,
    Stopped,
    /// Сервер ответил не по протоколу.
    Protocol,
}
