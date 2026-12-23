//! Начало и конец каждого столбца с учётом накопления.

use crate::{Chart, Grouping};

/// Отрезки рядов с номерами `chosen`, в том же порядке. Накопление считается
/// среди них.
pub(super) fn spans(chart: &Chart, chosen: &[usize], count: usize) -> Vec<Vec<Option<(f64, f64)>>> {
    let value = |series: usize, index: usize| {
        let points = &chart.series[series].values.points;
        points.get(index).copied().flatten()
    };
    let mut output = vec![vec![None; count]; chosen.len()];
    for index in 0..count {
        let values = chosen.iter().filter_map(|series| value(*series, index));
        let total: f64 = values.map(f64::abs).sum();
        let (mut above, mut below) = (0.0, 0.0);
        for (series, spans) in chosen.iter().zip(&mut output) {
            let Some(raw) = value(*series, index) else {
                continue;
            };
            spans[index] = Some(match chart.grouping {
                Grouping::Clustered => (0.0, raw),
                grouping => {
                    let part = match grouping == Grouping::Percent && total > 0.0 {
                        true => raw / total,
                        false => raw,
                    };
                    let base = if part >= 0.0 { &mut above } else { &mut below };
                    let from = *base;
                    *base += part;
                    (from, *base)
                }
            });
        }
    }
    output
}
