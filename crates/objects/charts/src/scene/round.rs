//! Круговая, кольцевая и лепестковая диаграммы.

use std::f64::consts::TAU;

use super::frame::axis;
use super::{Anchor, Mark, Number, Plot, Scene, estimate, label, paint, point_paint};
use crate::{Chart, Paint};

impl Scene {
    pub(super) fn pie(&mut self, chart: &Chart, plot: &Plot, size: f64, number: Number) {
        let Some(series) = chart.series.first() else {
            return;
        };
        let values: Vec<f64> = series
            .values
            .points
            .iter()
            .map(|value| value.unwrap_or(0.0).max(0.0))
            .collect();
        let total: f64 = values.iter().sum();
        if total <= 0.0 {
            return;
        }
        let radius = plot.width.min(plot.height) / 2.0;
        let hole = radius * chart.hole.clamp(0.0, 0.95);
        let (x, y) = (plot.left + plot.width / 2.0, plot.top + plot.height / 2.0);
        let at = |angle: f64, radius: f64| (x + radius * angle.sin(), y - radius * angle.cos());
        let names = chart.categories();
        let mut labels = Vec::new();
        let mut from = 0.0;
        for (index, value) in values.iter().enumerate() {
            let sweep = value / total * TAU;
            let paint = point_paint(chart, 0, index);
            // Кусок кольца выпуклым не бывает, поэтому он режется мельче.
            let widest = if hole > 0.0 { TAU / 48.0 } else { TAU / 3.0 };
            let pieces = (sweep / widest).ceil().max(1.0) as usize;
            for piece in 0..pieces {
                let part = sweep / pieces as f64;
                // Небольшой нахлёст скрывает щель между кусками одного сектора.
                let lap = if piece > 0 { 0.02_f64.min(part) } else { 0.0 };
                let start = from + part * piece as f64 - lap;
                let part = part + lap;
                let steps = (part / TAU * 96.0).ceil().max(1.0) as usize;
                let angle = |step: usize| start + part * step as f64 / steps as f64;
                let mut points: Vec<_> = (0..=steps).map(|step| at(angle(step), radius)).collect();
                match hole > 0.0 {
                    true => points.extend((0..=steps).rev().map(|step| at(angle(step), hole))),
                    false => points.push((x, y)),
                }
                self.marks.push(Mark::Sector { points, paint });
            }
            let shown = series.labels.unwrap_or(chart.labels);
            let name = names.get(index).map_or("", String::as_str);
            let text = label(shown, *value, value / total, name, number);
            if !text.is_empty() && *value > 0.0 {
                let place = match hole > 0.0 {
                    true => (radius + hole) / 2.0,
                    false => radius * 0.7,
                };
                labels.push((at(from + sweep / 2.0, place), text));
            }
            from += sweep;
        }
        for (at, text) in labels {
            self.text(at, size, Anchor::Middle, text);
        }
    }

    pub(super) fn radar(&mut self, chart: &Chart, plot: &Plot, size: f64, number: Number) {
        let names = chart.categories();
        let count = names.len();
        if count < 3 {
            return;
        }
        let values = chart.series.iter().flat_map(|own| &own.values.points);
        let axis = axis(values.copied().flatten(), true, &chart.up);
        let radius = (plot.height / 2.0 - size * 1.4).min(plot.width / 2.0 - size * 3.0);
        if radius <= 0.0 {
            return;
        }
        let (x, y) = (plot.left + plot.width / 2.0, plot.top + plot.height / 2.0);
        let at = |index: usize, share: f64| {
            let angle = TAU * index as f64 / count as f64;
            let radius = radius * share.clamp(0.0, 1.0);
            (x + radius * angle.sin(), y - radius * angle.cos())
        };
        let ring = |share: f64| (0..=count).map(|index| at(index % count, share)).collect();
        for tick in axis.ticks() {
            let share = axis.share(tick);
            if share > 0.0 && share <= 1.0 && chart.up.grid {
                self.marks.push(Mark::Line {
                    points: ring(share),
                    width: 0.5,
                    paint: Paint::Grid,
                });
            }
        }
        for (index, name) in names.iter().enumerate() {
            self.grid((x, y), at(index, 1.0));
            let (left, top) = at(index, 1.0);
            let (away, below) = ((left - x) / radius, (top - y) / radius);
            let anchor = match away {
                away if away > 0.2 => Anchor::Start,
                away if away < -0.2 => Anchor::End,
                _ => Anchor::Middle,
            };
            let place = (left + away * size * 0.6, top + below * size * 0.9);
            // Длинная подпись не выходит за край диаграммы.
            let room = match anchor {
                Anchor::Start => plot.left + plot.width - place.0 + size,
                Anchor::End => place.0 - plot.left + size,
                Anchor::Middle => plot.width,
            };
            let name = super::fit(name.clone(), room.max(estimate("…", size)), size);
            self.text(place, size, anchor, name);
        }
        for (series, own) in chart.series.iter().enumerate() {
            let points = own.values.points.iter().enumerate();
            let mut points: Vec<(f64, f64)> = points
                .filter_map(|(index, value)| Some(at(index, axis.share((*value)?))))
                .collect();
            if points.len() == count {
                points.push(points[0]);
            }
            self.run(&points, own.trace, paint(chart, series));
        }
        if !chart.up.is_hidden {
            for tick in axis.ticks().filter(|tick| axis.share(*tick) <= 1.0) {
                let (_, y) = at(0, axis.share(tick));
                self.text((x - size * 0.4, y), size, Anchor::End, number(tick));
            }
        }
    }
}
