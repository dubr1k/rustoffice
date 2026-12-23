//! Точечная и пузырьковая диаграммы.

use super::frame::{Scales, axis};
use super::{Anchor, Mark, Number, Plot, Scene, label, paint};
use crate::{Chart, ChartKind, Series};

/// Точка ряда: X, Y и площадь круга.
fn points(series: &Series) -> Vec<(f64, f64, f64)> {
    // Текст координатой быть не может: такие точки идут по порядку.
    let has_places = series.positions.points.iter().any(Option::is_some);
    let values = series.values.points.iter().enumerate();
    let points = values.filter_map(|(index, value)| {
        let x = match series.positions.points.get(index) {
            Some(x) if has_places => (*x)?,
            _ => index as f64 + 1.0,
        };
        let size = series.sizes.points.get(index).copied().flatten();
        Some((x, (*value)?, size.unwrap_or(1.0)))
    });
    points.collect()
}

impl Scene {
    pub(super) fn scatter(&mut self, chart: &Chart, plot: Plot, size: f64, number: Number) {
        let all: Vec<(f64, f64, f64)> = chart.series.iter().flat_map(points).collect();
        let across = axis(all.iter().map(|point| point.0), false, &chart.across);
        let up = axis(all.iter().map(|point| point.1), false, &chart.up);
        let scales = Scales {
            first: up,
            second: None,
        };
        let area = self.axes(chart, plot, &scales, size, false, number);
        let ticks = across.ticks().map(|tick| (across.share(tick), tick));
        for (share, tick) in ticks.filter(|(share, _)| (0.0..=1.0).contains(share)) {
            let x = area.left + area.width * share;
            if chart.across.grid {
                self.grid((x, area.top), (x, area.top + area.height));
            }
            if !chart.across.is_hidden {
                let at = (x, area.top + area.height + size);
                self.text(at, size, Anchor::Middle, number(tick));
            }
        }
        let largest = all.iter().map(|point| point.2).fold(0.0, f64::max);
        let widest = area.width.min(area.height) / 8.0;
        let is_bubble = chart.kind == ChartKind::Bubble;
        for (index, series) in chart.series.iter().enumerate() {
            let shown = series.labels.unwrap_or(chart.labels);
            let points: Vec<(f64, f64, f64, f64)> = points(series)
                .into_iter()
                .map(|(x, y, weight)| (across.share(x), up.share(y), weight, y))
                // За заданными границами осей точек не видно.
                .filter(|(x, y, ..)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y))
                .collect();
            let at = |x: f64, y: f64| {
                (
                    area.left + area.width * x,
                    area.top + area.height * (1.0 - y),
                )
            };
            if is_bubble {
                for (x, y, weight, _) in &points {
                    let radius = match largest > 0.0 && *weight > 0.0 {
                        true => widest * (weight / largest).sqrt(),
                        false => continue,
                    };
                    let (x, y) = at(*x, *y);
                    let paint = paint(chart, index);
                    self.marks.push(Mark::Bubble {
                        x,
                        y,
                        radius,
                        paint,
                    });
                }
            } else {
                let places: Vec<(f64, f64)> = points.iter().map(|(x, y, ..)| at(*x, *y)).collect();
                self.run(&places, series.trace, paint(chart, index));
            }
            for (x, y, _, value) in points {
                let text = label(shown, value, 0.0, "", number);
                if !text.is_empty() {
                    let (x, y) = at(x, y);
                    self.text((x, y - size * 0.8), size, Anchor::Middle, text);
                }
            }
        }
    }
}
