//! Источники данных, которые описаны в файле: подключения, запросы Power Query
//! и модель данных. Файл их только описывает: сами они не выполняются, расчёт
//! начинает пользователь.

/// Откуда подключение берёт данные.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ConnectionKind {
    Odbc,
    OleDb,
    Web,
    Text,
    /// Модель данных книги.
    Model,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Query {
    /// Имена привязок внешнего let в порядке объявления, если они распознаны.
    pub steps: Vec<String>,
    pub name: String,
    pub text: String,
    /// Описание перед запросом вместе со скобками. Сохраняется как есть.
    pub attributes: String,
}

/// Таблица листа, в которую загружен запрос.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueryLoad {
    pub query: String,
    pub table: String,
}

/// Модель, которую Excel хранит в двоичном виде. Известны только имена.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DataModel {
    pub tables: Vec<String>,
    pub relations: Vec<ModelRelation>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelRelation {
    /// Таблица и столбец с повторами.
    pub from: (String, String),
    /// Таблица и столбец с ключами.
    pub to: (String, String),
}

/// Таблицы, которые Power Pivot хранит в самой книге.
pub trait StoredTables: std::fmt::Debug + Send + Sync {
    /// Таблицы, связи, меры и показатели. Таблицы ссылаются на
    /// [`ro_model::TableSource::Stored`].
    fn model(&self) -> Result<ro_model::Model, ro_model::Fault>;

    fn read(&self, table: &str) -> Result<Vec<ro_model::SourceColumn>, ro_model::Fault>;
}

/// Данные Power Pivot открытой книги. Другим участникам не передаются.
#[derive(Debug, Clone)]
pub struct StoredModel(pub std::sync::Arc<dyn StoredTables>);

impl PartialEq for StoredModel {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for StoredModel {}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DataSources {
    pub connections: Vec<Connection>,
    pub queries: Vec<Query>,
    pub model: Option<DataModel>,
    #[serde(skip)]
    pub stored: Option<StoredModel>,
    /// Модель RustOffice: таблицы, связи, меры.
    pub definition: ro_model::Model,
    pub loads: Vec<QueryLoad>,
}

impl DataSources {
    pub fn is_empty(&self) -> bool {
        self.connections.is_empty()
            && self.queries.is_empty()
            && self.model.is_none()
            && self.definition.is_empty()
    }
}
