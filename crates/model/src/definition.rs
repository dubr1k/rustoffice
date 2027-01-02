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
    /// Таблица, сохранённая в модели Power Pivot этой же книги.
    Stored(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculatedColumn {
    pub name: String,
    pub formula: String,
}

/// Порядок значений столбца: месяцы по номеру, а не по алфавиту.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortedColumn {
    pub column: String,
    /// Столбец той же таблицы, по которому идёт порядок.
    pub by: String,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sorted: Vec<SortedColumn>,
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

/// Показатель KPI: цель для меры и пороги в процентах от цели.
///
/// Цель и статус доступны как меры `[Мера Goal]` и `[Мера Status]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kpi {
    pub measure: String,
    /// Формула DAX или число.
    pub goal: String,
    /// Граница между плохим и средним значением.
    pub low: u32,
    /// Граница между средним и хорошим значением.
    pub high: u32,
    /// Хорошо, когда значение меньше цели: границы читаются наоборот.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_lower_better: bool,
    /// Своя формула статуса. С ней пороги не участвуют: так показатель приходит
    /// из Power Pivot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

impl Kpi {
    pub fn goal_name(&self) -> String {
        format!("{} Goal", self.measure)
    }

    pub fn status_name(&self) -> String {
        format!("{} Status", self.measure)
    }

    /// Статус: −1 плохо, 0 средне, 1 хорошо. Без значения или цели — пусто.
    pub(crate) fn status_formula(&self) -> String {
        if let Some(own) = &self.status {
            return own.clone();
        }
        let name = |own: &str| own.replace(']', "]]");
        let (low, high) = (f64::from(self.low) / 100.0, f64::from(self.high) / 100.0);
        let steps = if self.is_lower_better {
            format!("IF(r > {high}, -1, IF(r > {low}, 0, 1))")
        } else {
            format!("IF(r < {low}, -1, IF(r < {high}, 0, 1))")
        };
        format!(
            "VAR v = [{}] VAR g = [{}] VAR r = DIVIDE(v, g) \
             RETURN IF(ISBLANK(v) || ISBLANK(r), BLANK(), {steps})",
            name(&self.measure),
            name(&self.goal_name())
        )
    }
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
    pub kpis: Vec<Kpi>,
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
            && self.kpis == other.kpis
    }

    pub fn table(&self, name: &str) -> Option<&ModelTable> {
        self.tables.iter().find(|own| same(&own.name, name))
    }

    pub fn kpi(&self, measure: &str) -> Option<&Kpi> {
        self.kpis.iter().find(|own| same(&own.measure, measure))
    }

    pub fn measure(&self, name: &str) -> Option<&Measure> {
        self.measures.iter().find(|own| same(&own.name, name))
    }
}
