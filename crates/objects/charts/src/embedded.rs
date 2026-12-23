//! Диаграмма слайда и документа: запись файла и таблица её данных.

use std::sync::Arc;

use crate::{Chart, ChartKind, Series};

/// Исходная диаграмма и её части с идентификаторами связей.
/// Модель отображения не содержит всех настроек и данных для редактирования.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChartSource {
    pub content: Arc<[u8]>,
    pub workbook: Option<(String, Arc<[u8]>)>,
    pub style: Option<ChartAppearance>,
    pub colors: Option<ChartAppearance>,
}

/// Тип связи сохраняется вместе с оформлением, поскольку у него есть разные версии.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChartAppearance {
    pub id: String,
    pub relation: String,
    pub content: Arc<[u8]>,
}

/// Ячейка таблицы данных.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum DataCell {
    #[default]
    Blank,
    Number(f64),
    Text(String),
}

impl DataCell {
    fn text(text: Option<&String>) -> Self {
        match text {
            Some(text) if !text.is_empty() => Self::Text(text.clone()),
            _ => Self::Blank,
        }
    }

    fn number(value: Option<&Option<f64>>) -> Self {
        value.copied().flatten().map_or(Self::Blank, Self::Number)
    }
}

impl Chart {
    /// Данные таблицей: сверху названия рядов, слева категории или координаты
    /// X. У пузырьковой диаграммы за значениями ряда стоят размеры.
    pub fn table(&self) -> Vec<Vec<DataCell>> {
        let is_numeric = self.kind.is_numeric();
        let has_sizes = self.kind == ChartKind::Bubble;
        let mut header = vec![DataCell::Blank];
        for own in &self.series {
            header.push(DataCell::text(Some(&own.title())));
            header.extend(has_sizes.then_some(DataCell::Blank));
        }
        let length = |own: &Series| {
            let first = match is_numeric {
                true => own.positions.points.len(),
                false => own.categories.points.len(),
            };
            own.values.points.len().max(first)
        };
        let count = self.series.iter().map(length).max().unwrap_or(0);
        let categories = self.series.iter().find(|own| match is_numeric {
            true => !own.positions.points.is_empty(),
            false => !own.categories.points.is_empty(),
        });
        let rows = (0..count).map(|index| {
            let first = categories.map(|own| match is_numeric {
                true => DataCell::number(own.positions.points.get(index)),
                false => DataCell::text(own.categories.points.get(index)),
            });
            let mut row = vec![first.unwrap_or_default()];
            for own in &self.series {
                row.push(DataCell::number(own.values.points.get(index)));
                if has_sizes {
                    row.push(DataCell::number(own.sizes.points.get(index)));
                }
            }
            row
        });
        std::iter::once(header).chain(rows).collect()
    }
}
