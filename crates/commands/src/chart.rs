//! Поля операций `insert_chart` и `set_chart`.

use ro_i18n::Phrase;
use ro_sheets::SeriesIn;
use ro_sheets::charts::{
    Chart, ChartChange, ChartKind, Grouping, Labels, Scheme, SeriesChange, Side,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::CommandError;
use crate::formatting::parse_color;

const KINDS: [(&str, ChartKind); 9] = [
    ("column", ChartKind::Column),
    ("bar", ChartKind::Bar),
    ("line", ChartKind::Line),
    ("area", ChartKind::Area),
    ("pie", ChartKind::Pie),
    ("scatter", ChartKind::Scatter),
    ("bubble", ChartKind::Bubble),
    ("radar", ChartKind::Radar),
    ("stock", ChartKind::Stock),
];
pub(crate) const KIND: &[&str] = &[
    "column", "bar", "line", "area", "pie", "scatter", "bubble", "radar", "stock",
];

const GROUPINGS: [(&str, Grouping); 3] = [
    ("clustered", Grouping::Clustered),
    ("stacked", Grouping::Stacked),
    ("percent", Grouping::Percent),
];
pub(crate) const GROUPING: &[&str] = &["clustered", "stacked", "percent"];

const LEGENDS: [(&str, Option<Side>); 5] = [
    ("none", None),
    ("right", Some(Side::Right)),
    ("left", Some(Side::Left)),
    ("top", Some(Side::Top)),
    ("bottom", Some(Side::Bottom)),
];
pub(crate) const LEGEND: &[&str] = &["none", "right", "left", "top", "bottom"];

const PALETTES: [(&str, Scheme); 8] = [
    ("colorful", Scheme::Colorful),
    ("shades1", Scheme::Shades(0)),
    ("shades2", Scheme::Shades(1)),
    ("shades3", Scheme::Shades(2)),
    ("shades4", Scheme::Shades(3)),
    ("shades5", Scheme::Shades(4)),
    ("shades6", Scheme::Shades(5)),
    ("gray", Scheme::Gray),
];
pub(crate) const PALETTE: &[&str] = &[
    "colorful", "shades1", "shades2", "shades3", "shades4", "shades5", "shades6", "gray",
];

pub(crate) const LABELS: &[&str] = &["none", "value", "percent", "category"];
pub(crate) const SERIES_IN: &[&str] = &["columns", "rows"];

/// Откуда диаграмма берёт числа.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChartData {
    /// Диапазон книги: `Итоги!A1:C5`.
    Range(String),
    /// Строки таблицы вместе с заголовками.
    Cells(Vec<Vec<Value>>),
}

/// Вид отдельного ряда.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    /// Номер ряда с единицы.
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_axis: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<bool>,
}

/// Диаграмма. Не указанные поля остаются прежними, пустая строка убирает
/// название.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartFields {
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<ChartData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_in: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grouping: Option<String>,
    /// Проценты радиуса круга.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<f64>,
    /// Возвращает границы оси, подобранные по данным.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_bounds: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<ChartSeries>,
    /// Место на слайде в пунктах.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f64; 4]>,
    /// Ячейка под левым верхним углом.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

fn is_false(value: &bool) -> bool {
    !value
}

const BAD_KIND: Phrase = Phrase::new(
    "kind принимает column, bar, line, area, pie, scatter, bubble, radar, stock",
    "kind takes column, bar, line, area, pie, scatter, bubble, radar, stock",
);
const BAD_GROUPING: Phrase = Phrase::new(
    "grouping принимает clustered, stacked, percent",
    "grouping takes clustered, stacked, percent",
);
const BAD_LEGEND: Phrase = Phrase::new(
    "legend принимает none, right, left, top, bottom",
    "legend takes none, right, left, top, bottom",
);
const BAD_PALETTE: Phrase = Phrase::new(
    "palette принимает colorful, gray и shades1–shades6",
    "palette takes colorful, gray and shades1 to shades6",
);
const BAD_DIRECTION: Phrase = Phrase::new(
    "series_in принимает columns или rows",
    "series_in takes columns or rows",
);

fn choose<T: Copy>(
    text: Option<&str>,
    known: &[(&str, T)],
    wrong: Phrase,
) -> Result<Option<T>, CommandError> {
    let Some(text) = text else {
        return Ok(None);
    };
    let found = known.iter().find(|(name, _)| *name == text);
    let found = found.ok_or_else(|| CommandError::invalid(&wrong))?;
    Ok(Some(found.1))
}

fn name_of<T: PartialEq>(value: &T, known: &[(&'static str, T)]) -> &'static str {
    let mut known = known.iter();
    known
        .find(|(_, own)| own == value)
        .map_or("", |(name, _)| name)
}

impl ChartFields {
    pub(crate) fn by(&self) -> Result<Option<SeriesIn>, CommandError> {
        let known = [("columns", SeriesIn::Columns), ("rows", SeriesIn::Rows)];
        choose(self.series_in.as_deref(), &known, BAD_DIRECTION)
    }

    /// Размер задают двумя числами сразу.
    pub(crate) fn size(&self) -> Result<Option<(f64, f64)>, CommandError> {
        match (self.width, self.height) {
            (Some(width), Some(height)) => Ok(Some((width, height))),
            (None, None) => Ok(None),
            _ => Err(CommandError::invalid(&Phrase::new(
                "укажите width и height вместе",
                "set width and height together",
            ))),
        }
    }

    pub(crate) fn change(&self) -> Result<ChartChange, CommandError> {
        let labels = match &self.labels {
            None => None,
            Some(names) => {
                let mut labels = Labels::default();
                for name in names {
                    match name.as_str() {
                        "none" => labels = Labels::default(),
                        "value" => labels.value = true,
                        "percent" => labels.percent = true,
                        "category" => labels.category = true,
                        _ => {
                            return Err(CommandError::invalid(&Phrase::new(
                                "labels принимает none, value, percent, category",
                                "labels takes none, value, percent, category",
                            )));
                        }
                    }
                }
                Some(labels)
            }
        };
        let bound = |value: Option<f64>| value.map(Some).or(self.auto_bounds.then_some(None));
        let series = self.series.iter().map(|own| {
            let index = own.index.checked_sub(1).ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "ряды считаются с единицы",
                    "series are numbered from 1",
                ))
            })?;
            Ok(SeriesChange {
                index,
                color: own.color.as_deref().map(parse_color).transpose()?,
                kind: choose(own.kind.as_deref(), &KINDS, BAD_KIND)?,
                is_secondary: own.second_axis,
                has_line: own.line,
                has_markers: own.markers,
                is_smooth: own.smooth,
            })
        });
        Ok(ChartChange {
            kind: choose(self.kind.as_deref(), &KINDS, BAD_KIND)?,
            grouping: choose(self.grouping.as_deref(), &GROUPINGS, BAD_GROUPING)?,
            hole: self.hole.map(|hole| hole / 100.0),
            title: self.title.clone(),
            legend: choose(self.legend.as_deref(), &LEGENDS, BAD_LEGEND)?,
            labels,
            scheme: choose(self.palette.as_deref(), &PALETTES, BAD_PALETTE)?,
            across_title: self.x_title.clone(),
            up_title: self.y_title.clone(),
            second_title: self.second_title.clone(),
            grid: self.grid,
            low: bound(self.low),
            high: bound(self.high),
            series: series.collect::<Result<_, CommandError>>()?,
        })
    }
}

/// Вид диаграммы словами операции.
pub(crate) fn kind_name(chart: &Chart) -> &'static str {
    name_of(&chart.kind, &KINDS)
}

pub(crate) fn grouping_name(chart: &Chart) -> Option<&'static str> {
    (chart.grouping != Grouping::Clustered).then(|| name_of(&chart.grouping, &GROUPINGS))
}

pub(crate) fn legend_name(chart: &Chart) -> &'static str {
    name_of(&chart.legend, &LEGENDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_names_match_the_parsed_ones() {
        assert!(KINDS.iter().map(|own| own.0).eq(KIND.iter().copied()));
        assert!(
            GROUPINGS
                .iter()
                .map(|own| own.0)
                .eq(GROUPING.iter().copied())
        );
        assert!(LEGENDS.iter().map(|own| own.0).eq(LEGEND.iter().copied()));
        assert!(PALETTES.iter().map(|own| own.0).eq(PALETTE.iter().copied()));
    }
}
