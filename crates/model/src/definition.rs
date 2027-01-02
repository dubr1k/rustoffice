use serde::{Deserialize, Serialize};

use crate::report::Report;

/// Откуда таблица модели берёт строки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableSource {
    /// Таблица или имя книги.
    Sheet(String),
    /// Запрос Power Query.
    Query(String),
    /// Вычисляемая таблица DAX.
    Formula(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculatedColumn {
    pub name: String,
    pub formula: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelTable {
    pub name: String,
    pub source: TableSource,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<CalculatedColumn>,
    /// Столбец дат календаря. Отбор по нему снимает другие отборы календаря.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_column: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measure {
    pub name: String,
    /// Таблица, под которой мера показана в списке.
    pub table: String,
    pub formula: String,
    /// Числовой формат Excel. Пусто — общий.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format: String,
}

/// Связь «многие к одному»: `from` повторяется, `to` уникален.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    pub from: (String, String),
    pub to: (String, String),
    #[serde(default = "yes")]
    pub is_active: bool,
    /// Отбор идёт и от таблицы с повторами к справочнику.
    #[serde(default)]
    pub both_ways: bool,
}

fn yes() -> bool {
    true
}

/// Отчёт, построенный на листе. Место хранит имя книги: оно само следует за
/// вставкой строк и переименованием листа.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedReport {
    /// Имя книги, которое указывает на ячейки отчёта.
    pub area: String,
    pub plan: Report,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    #[serde(default)]
    pub tables: Vec<ModelTable>,
    #[serde(default)]
    pub relations: Vec<Relation>,
    #[serde(default)]
    pub measures: Vec<Measure>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<PlacedReport>,
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

impl Model {
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
            && self.relations.is_empty()
            && self.measures.is_empty()
            && self.reports.is_empty()
    }

    /// Дают ли две модели одни и те же числа. Отчёты на расчёт не влияют.
    pub fn counts_as(&self, other: &Self) -> bool {
        self.tables == other.tables
            && self.relations == other.relations
            && self.measures == other.measures
    }

    pub fn table(&self, name: &str) -> Option<&ModelTable> {
        self.tables.iter().find(|own| same(&own.name, name))
    }

    pub fn measure(&self, name: &str) -> Option<&Measure> {
        self.measures.iter().find(|own| same(&own.name, name))
    }
}
