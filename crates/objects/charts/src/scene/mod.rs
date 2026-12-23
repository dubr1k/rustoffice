//! Построение диаграммы в прямоугольнике заданного размера.

mod bars;
mod frame;
mod points;
mod round;
mod spans;

use crate::{Chart, ChartKind, Labels, Paint, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        paint: Paint,
    },
    Line {
        points: Vec<(f64, f64)>,
        width: f64,
        paint: Paint,
    },
    /// Выпуклый кусок круга или кольца.
    Sector {
        points: Vec<(f64, f64)>,
        paint: Paint,
    },
    Polygon {
        points: Vec<(f64, f64)>,
        paint: Paint,
    },
    Dot {
        x: f64,
        y: f64,
        radius: f64,
        paint: Paint,
    },
    /// Полупрозрачный круг: пузырьки перекрывают друг друга.
    Bubble {
        x: f64,
        y: f64,
        radius: f64,
        paint: Paint,
    },
    /// `y` — середина строки.
    Text {
        x: f64,
        y: f64,
        size: f64,
        anchor: Anchor,
        text: String,
        paint: Paint,
    },
    /// Строка, повёрнутая против часовой стрелки. Точка — её середина.
    Upright {
        x: f64,
        y: f64,
        size: f64,
        text: String,
        paint: Paint,
    },
}

/// Готовые фигуры в порядке рисования.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub marks: Vec<Mark>,
}

#[derive(Debug, Clone, Copy)]
struct Plot {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

type Number<'a> = &'a dyn Fn(f64) -> String;

/// Примерная ширина строки. Точные метрики пакету недоступны.
fn estimate(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * size * 0.56
}

fn widest<'a>(texts: impl Iterator<Item = &'a str>, size: f64) -> f64 {
    texts.map(|text| estimate(text, size)).fold(0.0, f64::max)
}

/// Строка не длиннее `width`.
fn fit(text: String, width: f64, size: f64) -> String {
    if estimate(&text, size) <= width {
        return text;
    }
    let count = (width / (size * 0.56)) as usize;
    let short: String = text.chars().take(count.saturating_sub(1)).collect();
    format!("{short}…")
}

impl Scene {
    /// `number` показывает деления оси на языке пользователя.
    pub fn build(chart: &Chart, width: f64, height: f64, number: Number) -> Self {
        let mut scene = Self::default();
        if let Some(color) = chart.background {
            scene.marks.push(Mark::Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
                paint: Paint::Exact(color),
            });
        }
        let percent = |value: f64| format!("{}%", number((value * 1000.0).round() / 10.0));
        let number: Number = if chart.is_percent { &percent } else { number };
        let size = (height / 22.0).clamp(7.0, 12.0);
        let mut plot = Plot {
            left: size,
            top: size,
            width: width - 2.0 * size,
            height: height - 2.0 * size,
        };
        if let Some(title) = chart.title.as_ref().filter(|title| !title.is_empty()) {
            let title = title.replace('\n', " ");
            let title = fit(title, width - size, size * 1.3);
            scene.text((width / 2.0, size * 1.4), size * 1.3, Anchor::Middle, title);
            plot.top += size * 2.0;
            plot.height -= size * 2.0;
        }
        if let Some(side) = chart.legend {
            scene.legend(chart, side, &mut plot, size);
        }
        if plot.width <= 4.0 * size || plot.height <= 3.0 * size {
            return scene;
        }
        match chart.kind {
            ChartKind::Pie => scene.pie(chart, &plot, size, number),
            ChartKind::Radar => scene.radar(chart, &plot, size, number),
            ChartKind::Scatter | ChartKind::Bubble => scene.scatter(chart, plot, size, number),
            _ => scene.categories(chart, plot, size, number),
        }
        scene
    }

    fn text(&mut self, (x, y): (f64, f64), size: f64, anchor: Anchor, text: String) {
        self.marks.push(Mark::Text {
            x,
            y,
            size,
            anchor,
            text,
            paint: Paint::Text,
        });
    }

    fn grid(&mut self, from: (f64, f64), to: (f64, f64)) {
        self.marks.push(Mark::Line {
            points: vec![from, to],
            width: 0.5,
            paint: Paint::Grid,
        });
    }

    fn legend(&mut self, chart: &Chart, side: Side, plot: &mut Plot, size: f64) {
        let names: Vec<String> = match chart.is_varied() {
            true => chart.categories(),
            false => chart.series.iter().map(crate::Series::title).collect(),
        };
        let paint = |index: usize| match chart.is_varied() {
            true => point_paint(chart, 0, index),
            false => paint(chart, index),
        };
        let mut entry = |x: f64, y: f64, index: usize, name: String| {
            self.marks.push(Mark::Rect {
                x,
                y: y - size * 0.4,
                width: size * 0.8,
                height: size * 0.8,
                paint: paint(index),
            });
            self.text((x + size * 1.1, y), size, Anchor::Start, name);
        };
        if matches!(side, Side::Left | Side::Right) {
            let texts = names.iter().map(String::as_str);
            let width = (widest(texts, size) + size * 1.8).min(plot.width * 0.35);
            let rows = names.len().min((plot.height / (size * 1.5)) as usize);
            let x = match side {
                Side::Left => plot.left,
                _ => plot.left + plot.width - width + size * 0.7,
            };
            let height = rows as f64 * size * 1.5;
            let top = plot.top + (plot.height - height) / 2.0 + size * 0.75;
            for (index, name) in names.into_iter().take(rows).enumerate() {
                let name = fit(name, width - size * 1.8, size);
                entry(x, top + size * 1.5 * index as f64, index, name);
            }
            plot.width -= width;
            if side == Side::Left {
                plot.left += width;
            }
            return;
        }
        let y = match side {
            Side::Top => plot.top + size * 0.5,
            _ => plot.top + plot.height - size * 0.5,
        };
        let advance = |name: &str| estimate(name, size) + size * 2.4;
        let total: f64 = names.iter().map(|name| advance(name)).sum();
        let mut x = plot.left + ((plot.width - total) / 2.0).max(0.0);
        for (index, name) in names.into_iter().enumerate() {
            let step = advance(&name);
            if x + step > plot.left + plot.width + size {
                break;
            }
            entry(x, y, index, name);
            x += step;
        }
        plot.height -= size * 1.8;
        if side == Side::Top {
            plot.top += size * 1.8;
        }
    }
}

fn paint(chart: &Chart, index: usize) -> Paint {
    let own = chart.series.get(index).and_then(|series| series.color);
    own.map_or_else(|| Paint::Accent(chart.accent(index)), Paint::Exact)
}

/// Цвет отдельной точки: собственный, по порядку или общий цвет ряда.
fn point_paint(chart: &Chart, series: usize, index: usize) -> Paint {
    let known = chart.series.get(series);
    if let Some(color) = known.and_then(|known| known.colors.get(&index)) {
        return Paint::Exact(*color);
    }
    match chart.is_varied() {
        true => Paint::Accent(index),
        false => paint(chart, series),
    }
}

/// Подпись точки: категория, значение и доля через точку с запятой.
fn label(shown: Labels, value: f64, share: f64, name: &str, number: Number) -> String {
    let mut parts = Vec::new();
    if shown.category && !name.is_empty() {
        parts.push(name.to_owned());
    }
    if shown.value {
        parts.push(number(value));
    }
    if shown.percent {
        parts.push(format!("{:.0}%", share * 100.0));
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataRange, Grouping, Series};

    fn chart(kind: ChartKind, grouping: Grouping) -> Chart {
        let series = |values: &[f64]| Series {
            values: DataRange {
                points: values.iter().copied().map(Some).collect(),
                ..DataRange::default()
            },
            ..Series::default()
        };
        Chart {
            kind,
            grouping,
            series: vec![series(&[10.0, 20.0]), series(&[30.0, -5.0])],
            legend: Some(Side::Bottom),
            title: Some("Итоги".into()),
            ..Chart::default()
        }
    }

    fn bars(scene: &Scene) -> Vec<(f64, f64)> {
        let marks = scene.marks.iter().filter_map(|mark| match mark {
            Mark::Rect {
                y, height, width, ..
            } if *width > 10.0 => Some((*y, *height)),
            _ => None,
        });
        marks.collect()
    }

    #[test]
    fn column_height_follows_value() {
        let number = |value: f64| value.to_string();
        let scene = Scene::build(
            &chart(ChartKind::Column, Grouping::Clustered),
            400.0,
            300.0,
            &number,
        );
        let bars = bars(&scene);
        assert_eq!(bars.len(), 4);
        assert!((bars[1].1 / bars[0].1 - 2.0).abs() < 1e-9);
        // Отрицательный столбец начинается там, где кончаются положительные.
        assert!((bars[3].0 - (bars[0].0 + bars[0].1)).abs() < 1e-9);
    }

    #[test]
    fn every_kind_stays_inside() {
        let number = |value: f64| value.to_string();
        for kind in ChartKind::ALL {
            for grouping in [Grouping::Clustered, Grouping::Stacked, Grouping::Percent] {
                let mut own = chart(kind, grouping);
                for series in &mut own.series {
                    series.values.points.push(Some(7.0));
                }
                own.series.push(own.series[0].clone());
                let scene = Scene::build(&own, 400.0, 300.0, &number);
                assert!(scene.marks.len() > 3, "{kind:?}");
                let inside =
                    |x: f64, y: f64| (-1.0..=401.0).contains(&x) && (-1.0..=301.0).contains(&y);
                for mark in &scene.marks {
                    let fits = match mark {
                        Mark::Rect {
                            x,
                            y,
                            width,
                            height,
                            ..
                        } => inside(*x, *y) && inside(x + width, y + height),
                        Mark::Line { points, .. }
                        | Mark::Sector { points, .. }
                        | Mark::Polygon { points, .. } => {
                            points.iter().all(|(x, y)| inside(*x, *y))
                        }
                        Mark::Dot { x, y, .. }
                        | Mark::Bubble { x, y, .. }
                        | Mark::Upright { x, y, .. }
                        | Mark::Text { x, y, .. } => inside(*x, *y),
                    };
                    assert!(fits, "{kind:?} {grouping:?} {mark:?}");
                }
            }
        }
        // Пустая диаграмма и крошечный размер не ломают построение.
        Scene::build(&Chart::default(), 5.0, 5.0, &number);
    }

    fn texts(scene: &Scene) -> Vec<&str> {
        let marks = scene.marks.iter().filter_map(|mark| match mark {
            Mark::Text { text, .. } => Some(text.as_str()),
            _ => None,
        });
        marks.collect()
    }

    #[test]
    fn points_have_labels_and_their_own_colors() {
        let number = |value: f64| value.to_string();
        let mut own = chart(ChartKind::Pie, Grouping::Clustered);
        own.legend = None;
        own.title = None;
        own.series[0].colors.insert(1, [1, 2, 3]);
        own.labels = Labels {
            percent: true,
            category: true,
            ..Labels::default()
        };
        own.hole = 0.5;
        let scene = Scene::build(&own, 300.0, 300.0, &number);
        assert_eq!(texts(&scene), ["1; 33%", "2; 67%"]);
        let paints: Vec<Paint> = scene
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Sector { paint, .. } => Some(*paint),
                _ => None,
            })
            .collect();
        assert!(paints.contains(&Paint::Accent(0)) && paints.contains(&Paint::Exact([1, 2, 3])));
        // Подпись отрицательного столбца стоит под ним.
        let mut own = chart(ChartKind::Column, Grouping::Clustered);
        own.is_percent = true;
        own.series = vec![own.series[1].clone()];
        own.series[0].values.points = vec![Some(0.525), Some(-0.1)];
        own.labels.value = true;
        let scene = Scene::build(&own, 400.0, 300.0, &number);
        assert!(texts(&scene).contains(&"52.5%"), "{:?}", texts(&scene));
        let place = |wanted: &str| {
            scene.marks.iter().rev().find_map(|mark| match mark {
                Mark::Text { y, text, .. } if text == wanted => Some(*y),
                _ => None,
            })
        };
        assert!(place("-10%") > place("52.5%"));
    }
}
