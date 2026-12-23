//! Остановка макроса между строками: что видит отладчик.

use crate::fault::Fault;
use crate::host::Location;

/// Строка, до которой дошло исполнение.
#[derive(Debug, Clone, Copy)]
pub struct Reached<'a> {
    pub module: &'a str,
    /// Строка модуля с единицы.
    pub line: usize,
    /// Сколько процедур вызвано друг из друга.
    pub depth: usize,
    /// На строке стоит оператор `Stop`.
    pub is_stop: bool,
}

/// Остановленный макрос. Это снимок: код его не меняет.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paused {
    /// Незаконченные процедуры, последняя вызванная — первой.
    pub calls: Vec<Call>,
    /// Ошибка, которую код не перехватывает. После неё макрос закончится.
    pub fault: Option<Fault>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub place: Location,
    /// Переменные и параметры процедуры. У далёких вызовов их нет.
    pub variables: Vec<Watched>,
    /// Переменные её модуля.
    pub shared: Vec<Watched>,
}

/// Значение для показа. Имена строчными буквами, как их хранит язык.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Watched {
    pub name: String,
    pub kind: String,
    pub value: String,
    /// Элементы массива, поля записи и объекта.
    pub parts: Vec<Watched>,
}
