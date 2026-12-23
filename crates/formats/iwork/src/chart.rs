//! Диаграммы: таблица данных хранится внутри самой диаграммы.

use std::collections::HashMap;

use ro_charts::{AxisLook, Chart, ChartKind, DataRange, Grouping, Labels, Series, Side, Trace};

use crate::file::{File, Message};
use crate::ids;
use crate::lost::Loss;
use crate::paint::{self, Ink, Keeper};

/// Свойства, которые добавлены к сообщению расширением.
const EXTENSION: u64 = 10_000;
/// Рядов и точек, которые ещё можно разглядеть.
const MAX_SERIES: usize = 1_000;
const MAX_POINTS: usize = 100_000;

/// Поля одного вида диаграммы в стилях рядов.
struct Kind {
    kind: ChartKind,
    grouping: Grouping,
    /// Заливка и линия ряда.
    fill: u64,
    stroke: u64,
    /// Подписи значений и отметки точек.
    labels: u64,
    marks: Option<u64>,
    hole: f64,
}

impl Kind {
    fn new(kind: ChartKind, fill: u64, stroke: u64, labels: u64) -> Self {
        Self {
            kind,
            grouping: Grouping::Clustered,
            fill,
            stroke,
            labels,
            marks: None,
            hole: 0.0,
        }
    }

    fn of(number: u64) -> Option<Self> {
        let column = || Self::new(ChartKind::Column, 13, 46, 39);
        let bar = || Self::new(ChartKind::Bar, 12, 46, 39);
        let area = || Self::new(ChartKind::Area, 11, 45, 38);
        let pie = || Self::new(ChartKind::Pie, 17, 52, 44);
        let stacked = |own: Self| Self {
            grouping: Grouping::Stacked,
            ..own
        };
        Some(match number {
            1 | 12 | 20 => column(),
            2 | 13 | 21 => bar(),
            3 | 14 => Self {
                marks: Some(33),
                ..Self::new(ChartKind::Line, 0, 48, 42)
            },
            4 | 15 => area(),
            5 | 16 => pie(),
            6 | 17 => stacked(column()),
            7 | 18 => stacked(bar()),
            8 | 19 => stacked(area()),
            9 | 23 => Self {
                marks: Some(36),
                ..Self::new(ChartKind::Scatter, 59, 53, 45)
            },
            10 | 11 => Self::new(ChartKind::Column, 16, 50, 43),
            22 | 24 => Self::new(ChartKind::Bubble, 55, 47, 40),
            25 | 26 => Self { hole: 0.5, ..pie() },
            27 => Self::new(ChartKind::Radar, 165, 172, 162),
            _ => return None,
        })
    }
}

/// Объёмные виды Excel показывает иначе, поэтому они становятся плоскими.
fn is_deep(number: u64) -> bool {
    (12..=19).contains(&number) || number == 26
}

/// Стиль ряда: собственный или взятый из темы по кругу.
struct Styles<'a> {
    private: HashMap<u64, Message<'a>>,
    theme: Vec<Message<'a>>,
}

impl<'a> Styles<'a> {
    fn read(file: &'a File, own: Message<'a>) -> Self {
        let kind = [ids::SERIES_STYLE];
        let theme = own.references(17);
        Self {
            private: sparse(file, own.message(18), ids::SERIES_STYLE),
            theme: theme.filter_map(|id| file.get(Some(id), &kind)).collect(),
        }
    }

    fn find<T>(&self, index: usize, get: impl Fn(Message<'a>) -> Option<T>) -> Option<T> {
        let private = self.private.get(&(index as u64));
        let theme = (!self.theme.is_empty()).then(|| &self.theme[index % self.theme.len()]);
        let mut all = private.into_iter().chain(theme);
        all.find_map(|own| get(own.message(EXTENSION)?))
    }
}

/// Перечень «номер и объект», где пропущены пустые места.
fn sparse<'a>(file: &'a File, own: Option<Message>, kind: u32) -> HashMap<u64, Message<'a>> {
    let own = own.unwrap_or_default();
    own.messages(2)
        .filter_map(|own| {
            let index = own.number(1)?;
            Some((index, file.get(own.reference(2), &[kind])?))
        })
        .collect()
}

fn values(row: Message) -> Vec<Option<f64>> {
    const DAY: f64 = 86_400.0;
    let values = row.messages(1).take(MAX_POINTS);
    values
        .map(|own| {
            let date = || own.float(4).or_else(|| own.float(2));
            own.float(1)
                .or_else(|| date().map(crate::table::moment))
                .or_else(|| own.float(3).map(|own| own / DAY))
        })
        .collect()
}

/// Переставляет строки и столбцы.
fn turned(rows: &[Vec<Option<f64>>]) -> Vec<Vec<Option<f64>>> {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..width.min(MAX_SERIES))
        .map(|column| {
            let own = rows.iter().map(|row| row.get(column).copied().flatten());
            own.collect()
        })
        .collect()
}

fn range<T>(points: Vec<T>) -> DataRange<T> {
    DataRange {
        formula: None,
        points,
    }
}

pub fn read(file: &File, id: u64, keeper: &mut dyn Keeper) -> Option<Chart> {
    let own = file.get(Some(id), &[ids::CHART])?.message(EXTENSION)?;
    let number = own.number(1)?;
    let Some(kind) = Kind::of(number) else {
        keeper.lose(Loss::Objects);
        return None;
    };
    if is_deep(number) {
        keeper.lose(Loss::Effect);
    }
    let grid = own.message(7)?;
    let rows: Vec<_> = grid.messages(3).take(MAX_POINTS).map(values).collect();
    let (row_names, column_names) = (grid.texts(1), grid.texts(2));
    // Ряд данных — строка или столбец таблицы.
    let (data, names, categories) = match own.number(5) {
        Some(2) => (turned(&rows), column_names, row_names),
        _ => (rows, row_names, column_names),
    };
    let styles = Styles::read(file, own);
    let details = sparse(file, own.message(19), ids::SERIES_NON_STYLE);
    let color = |index: usize| {
        let fill = styles.find(index, |own| paint::flat_fill(own.message(kind.fill)?));
        let stroke = || {
            styles.find(index, |own| {
                Ink::read(own.message(kind.stroke)?.message(1)?)
            })
        };
        let is_drawn = matches!(kind.kind, ChartKind::Line);
        let own = if is_drawn {
            stroke()
        } else {
            fill.or_else(stroke)
        };
        own.map(Ink::flat)
    };
    let detail = |index: usize, field: u64| {
        let own = details.get(&(index as u64))?;
        own.message(EXTENSION)?.flag(field)
    };
    let name = |index: usize| range(names.get(index).cloned().into_iter().collect());
    let shown = data.len().min(MAX_SERIES);
    let series: Vec<Series> = if kind.kind == ChartKind::Pie {
        vec![pie(&data[..shown], &names, &categories, color)]
    } else if kind.kind.is_numeric() {
        let steps = if kind.kind == ChartKind::Bubble { 3 } else { 2 };
        let is_shared = own.number(2) == Some(2);
        numeric(&data[..shown], steps, is_shared, |index| Series {
            name: name(index),
            color: color(index),
            trace: Trace {
                line: detail(index, 29).unwrap_or(false),
                marker: true,
                smooth: false,
            },
            ..Series::default()
        })
    } else {
        let all = data.into_iter().take(shown).enumerate();
        all.map(|(index, values)| Series {
            name: name(index),
            categories: range(categories.clone()),
            values: range(values),
            color: color(index),
            trace: Trace {
                marker: kind
                    .marks
                    .and_then(|field| detail(index, field))
                    .unwrap_or(false),
                ..Trace::default()
            },
            // Чем показан ряд, файл говорит числом без описания. Обычно
            // столбцы стоят первыми, а линии поверх них.
            overlay: (matches!(number, 10 | 11) && index > 0).then_some(ChartKind::Line),
            is_secondary: number == 11 && index > 0,
            ..Series::default()
        })
        .collect()
    };
    if matches!(number, 10 | 11) {
        keeper.lose(Loss::Mixed);
    }
    let whole = file.get(own.reference(10), &[ids::CHART_NON_STYLE]);
    let whole = whole
        .and_then(|own| own.message(EXTENSION))
        .unwrap_or_default();
    let has_title = whole.flag(21).unwrap_or(false);
    let axis = |field: u64, shown: u64, title: u64| {
        let id = own.references(field).next();
        let own = file.get(id, &[ids::AXIS_NON_STYLE]);
        let own = own
            .and_then(|own| own.message(EXTENSION))
            .unwrap_or_default();
        let has_title = own.flag(shown).unwrap_or(false);
        let limit = |field: u64| own.message(field)?.float(1);
        AxisLook {
            title: own.text(title).filter(|text| has_title && !text.is_empty()),
            low: limit(18),
            high: limit(17),
            ..AxisLook::default()
        }
    };
    let has_labels = (0..shown).any(|index| detail(index, kind.labels) == Some(true));
    let is_pie = kind.kind == ChartKind::Pie;
    let across = axis(16, 13, 15);
    Some(Chart {
        kind: kind.kind,
        grouping: kind.grouping,
        title: whole.text(23).filter(|text| has_title && !text.is_empty()),
        series,
        legend: whole.flag(20).unwrap_or(false).then_some(Side::Bottom),
        labels: Labels {
            value: has_labels && !is_pie,
            percent: has_labels && is_pie,
            category: false,
        },
        varies: is_pie,
        hole: match kind.hole > 0.0 {
            true => whole.float(27).unwrap_or(kind.hole).clamp(0.1, 0.9),
            false => 0.0,
        },
        // Границы оси есть только у чисел.
        across: match kind.kind.is_numeric() {
            true => across,
            false => AxisLook {
                low: None,
                high: None,
                ..across
            },
        },
        up: AxisLook {
            grid: true,
            ..axis(14, 14, 16)
        },
        ..Chart::default()
    })
}

/// Круг: доли — это отдельные ряды по одному значению.
fn pie(
    data: &[Vec<Option<f64>>],
    names: &[String],
    categories: &[String],
    color: impl Fn(usize) -> Option<[u8; 3]>,
) -> Series {
    let (values, words) = match data {
        [single] if single.len() > 1 => (single.clone(), categories),
        all => {
            let first = all.iter().map(|own| own.first().copied().flatten());
            (first.collect(), names)
        }
    };
    let colors = (0..values.len()).filter_map(|index| Some((index, color(index)?)));
    Series {
        categories: range(words.to_vec()),
        colors: colors.collect(),
        values: range(values),
        ..Series::default()
    }
}

/// Точки: ряды таблицы идут по два (X, Y) или по три (X, Y, размер). Общий X
/// стоит первым.
fn numeric(
    data: &[Vec<Option<f64>>],
    steps: usize,
    is_shared: bool,
    make: impl Fn(usize) -> Series,
) -> Vec<Series> {
    let mut output = Vec::new();
    let (shared, start) = match is_shared {
        true => (data.first(), 1),
        false => (None, 0),
    };
    let width = steps - usize::from(is_shared);
    for (index, own) in data
        .get(start..)
        .unwrap_or_default()
        .chunks(width)
        .enumerate()
    {
        let mut own = own.iter();
        let Some(positions) = shared.or_else(|| own.next()) else {
            continue;
        };
        let Some(values) = own.next() else {
            continue;
        };
        output.push(Series {
            positions: range(positions.clone()),
            values: range(values.clone()),
            sizes: range(own.next().cloned().unwrap_or_default()),
            ..make(index)
        });
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pie_takes_one_value_from_each_series() {
        let data = [vec![Some(3.0), Some(9.0)], vec![Some(5.0), Some(9.0)]];
        let names = ["А".to_owned(), "Б".to_owned()];
        let own = pie(&data, &names, &[], |_| None);
        assert_eq!(own.values.points, [Some(3.0), Some(5.0)]);
        assert_eq!(own.categories.points, names);
    }

    #[test]
    fn points_share_the_first_row() {
        let data = [vec![Some(1.0)], vec![Some(2.0)], vec![Some(3.0)]];
        let own = numeric(&data, 2, true, |_| Series::default());
        assert_eq!(own.len(), 2);
        assert_eq!(own[1].positions.points, [Some(1.0)]);
        assert_eq!(own[1].values.points, [Some(3.0)]);
    }
}
