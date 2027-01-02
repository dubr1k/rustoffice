use std::collections::HashMap;
use std::sync::Arc;

use crate::fault::Fault;
use crate::kind::{Base, Detail, Kind};
use crate::value::{Cell, Record, Value};

/// Имена столбцов или полей. Общие для всех строк таблицы.
#[derive(Debug, Clone, Default)]
pub struct Names {
    list: Vec<Arc<str>>,
    index: HashMap<Arc<str>, usize>,
}

impl PartialEq for Names {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list
    }
}

impl Names {
    pub fn new(list: Vec<Arc<str>>) -> Result<Arc<Self>, Fault> {
        let mut index = HashMap::with_capacity(list.len());
        for (at, name) in list.iter().enumerate() {
            if index.insert(name.clone(), at).is_some() {
                return Err(Fault::expression(
                    format!("имя {name} повторяется"),
                    format!("the name {name} is duplicated"),
                ));
            }
        }
        Ok(Arc::new(Self { list, index }))
    }

    /// `Column1`, `Column2` и дальше.
    pub fn numbered(count: usize) -> Arc<Self> {
        let list: Vec<Arc<str>> = (1..=count).map(|at| format!("Column{at}").into()).collect();
        let index = list.iter().cloned().zip(0..).collect();
        Arc::new(Self { list, index })
    }

    pub fn list(&self) -> &[Arc<str>] {
        &self.list
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn position(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    pub fn require(&self, name: &str) -> Result<usize, Fault> {
        self.position(name).ok_or_else(|| {
            Fault::expression(
                format!("столбец {name} не найден"),
                format!("the column {name} of the table wasn't found"),
            )
        })
    }
}

pub type Row = Arc<[Cell]>;

#[derive(Debug, Clone)]
pub struct Table {
    pub names: Arc<Names>,
    pub kinds: Arc<[Kind]>,
    pub rows: Arc<Vec<Row>>,
    /// Уточнения типа таблицы, в том числе первичный ключ и ключ разбиения.
    pub(crate) detail: Option<Arc<Detail>>,
}

impl Table {
    pub fn new(names: Arc<Names>, rows: Vec<Row>) -> Self {
        let kinds = vec![Kind::ANY; names.len()].into();
        Self::typed(names, kinds, rows)
    }

    /// Ширина каждой строки обязана совпадать с числом имён.
    pub fn typed(names: Arc<Names>, kinds: Arc<[Kind]>, rows: Vec<Row>) -> Self {
        debug_assert!(rows.iter().all(|row| row.len() == names.len()));
        debug_assert_eq!(kinds.len(), names.len());
        Self {
            names,
            kinds,
            rows: Arc::new(rows),
            detail: None,
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        let names = self.names.list().iter().cloned();
        Kind {
            parts: Some(names.zip(self.kinds.iter().cloned()).collect()),
            detail: self.detail.clone(),
            ..Kind::new(Base::Table)
        }
    }

    /// Сохраняет ключи, когда список столбцов задан явным типом.
    pub(crate) fn with_schema(mut self, schema: &Value) -> Self {
        if let Value::Type(kind) = schema
            && kind.base == Base::Table
        {
            self.detail = kind.detail.clone();
        }
        self
    }

    pub fn width(&self) -> usize {
        self.names.len()
    }

    /// Та же таблица с другими строками.
    #[must_use]
    pub fn with_rows(&self, rows: Vec<Row>) -> Self {
        let mut table = Self::typed(self.names.clone(), self.kinds.clone(), rows);
        table.detail = self.detail.clone();
        table
    }

    pub fn record(&self, row: &Row) -> Value {
        Value::Record(Record {
            names: self.names.clone(),
            cells: row.clone(),
        })
    }

    pub fn column(&self, at: usize) -> impl Iterator<Item = &Cell> {
        self.rows.iter().map(move |row| &row[at])
    }
}
