//! Источники данных, которые описаны в файле: подключения, запросы Power Query
//! и модель данных. Книга их хранит и показывает, но не выполняет.

/// Откуда подключение берёт данные.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionKind {
    Odbc,
    OleDb,
    Web,
    Text,
    /// Модель данных книги.
    Model,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub name: String,
    pub description: String,
    pub kind: ConnectionKind,
    /// Строка подключения, адрес или файл. Пароли и ключи заменены звёздочками.
    pub source: String,
    /// Запрос или имя таблицы.
    pub command: String,
    /// Файл просит обновлять данные при открытии. Программа этого не делает.
    pub refreshes_on_open: bool,
}

/// Запрос Power Query на языке M.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// Имена привязок внешнего let в порядке объявления, если они распознаны.
    pub steps: Vec<String>,
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataModel {
    pub tables: Vec<String>,
    pub relations: Vec<ModelRelation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRelation {
    /// Таблица и столбец с повторами.
    pub from: (String, String),
    /// Таблица и столбец с ключами.
    pub to: (String, String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataSources {
    pub connections: Vec<Connection>,
    pub queries: Vec<Query>,
    pub model: Option<DataModel>,
}

impl DataSources {
    pub fn is_empty(&self) -> bool {
        self.connections.is_empty() && self.queries.is_empty() && self.model.is_none()
    }
}
