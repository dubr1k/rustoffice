//! Оси с делениями, сеткой и названиями.

use super::{Anchor, Mark, Number, Plot, Scene, estimate, fit, widest};
use crate::{Axis, AxisLook, Chart, Paint};

/// Вокруг графика: ось значений слева и, если нужна, вторая справа.
pub(super) struct Scales {
    pub first: Axis,
    pub second: Option<Axis>,
}

/// Подбирает ось и ставит заданные границы.
pub(super) fn axis(values: impl Iterator<Item = f64>, from_zero: bool, look: &AxisLook) -> Axis {
    let mut axis = Axis::around(values, from_zero);
    if let Some(low) = look.low.filter(|low| *low < look.high.unwrap_or(axis.high)) {
        axis.low = low;
    }
    if let Some(high) = look.high.filter(|high| *high > axis.low) {
        axis.high = high;
    }
    axis.refined()
}

impl Scene {
    /// Рисует названия осей и деления. Возвращает область самого графика.
    /// `is_lying` — значения отложены по горизонтали.
    pub(super) fn axes(
        &mut self,
        chart: &Chart,
        mut plot: Plot,
        scales: &Scales,
        size: f64,
        is_lying: bool,
        number: Number,
    ) -> Plot {
        // У лежащих столбцов ось значений внизу, категории слева.
        let (below, beside) = match is_lying {
            true => (&chart.up.title, &chart.across.title),
            false => (&chart.across.title, &chart.up.title),
        };
        let room = size * 1.6;
        let place = |title: &Option<String>| title.clone().filter(|text| !text.is_empty());
        let (below, beside) = (place(below), place(beside));
        let far = place(&chart.second.title).filter(|_| scales.second.is_some());
        if below.is_some() {
            plot.height -= room;
        }
        if beside.is_some() {
            plot.left += room;
            plot.width -= room;
        }
        if far.is_some() {
            plot.width -= room;
        }
        let area = self.ticks(chart, plot, scales, size, is_lying, number);
        if let Some(color) = chart.field {
            let back = Mark::Rect {
                x: area.left,
                y: area.top,
                width: area.width,
                height: area.height,
                paint: Paint::Exact(color),
            };
            // Поле лежит под сеткой, но над фоном диаграммы.
            let at = usize::from(chart.background.is_some()).min(self.marks.len());
            self.marks.insert(at, back);
        }
        if let Some(text) = below {
            let text = fit(text, area.width, size);
            let at = (
                area.left + area.width / 2.0,
                plot.top + plot.height + size * 0.8,
            );
            self.text(at, size, Anchor::Middle, text);
        }
        let middle = area.top + area.height / 2.0;
        for (text, x) in [
            (beside, plot.left - size * 0.9),
            (far, plot.left + plot.width + size * 0.9),
        ] {
            if let Some(text) = text {
                self.marks.push(Mark::Upright {
                    x,
                    y: middle,
                    size,
                    text: fit(text, area.height, size),
                    paint: Paint::Text,
                });
            }
        }
        area
    }

    fn ticks(
        &mut self,
        chart: &Chart,
        plot: Plot,
        scales: &Scales,
        size: f64,
        is_lying: bool,
        number: Number,
    ) -> Plot {
        let texts = |axis: &Axis, look: &AxisLook| -> Vec<(f64, String)> {
            let ticks = axis.ticks();
            ticks
                .map(|tick| (axis.share(tick), tick))
                .filter(|(share, _)| (-1e-9..=1.0 + 1e-9).contains(share))
                .map(|(share, tick)| match look.is_hidden {
                    true => (share, String::new()),
                    false => (share, number(tick)),
                })
                .collect()
        };
        let first = texts(&scales.first, &chart.up);
        let second = scales.second.as_ref();
        let second = second.map_or(Vec::new(), |axis| texts(axis, &chart.second));
        let room = |labels: &[(f64, String)]| match labels.is_empty() {
            true => 0.0,
            false => widest(labels.iter().map(|(_, text)| text.as_str()), size) + size * 0.6,
        };
        let area = match is_lying {
            true => Plot {
                height: plot.height - size * 1.6,
                ..plot
            },
            false => Plot {
                left: plot.left + room(&first),
                top: plot.top + size * 0.5,
                width: plot.width - room(&first) - room(&second),
                height: plot.height - size * 2.1,
            },
        };
        for (share, text) in first {
            if is_lying {
                let x = area.left + area.width * share;
                if chart.up.grid {
                    self.grid((x, area.top), (x, area.top + area.height));
                }
                let at = (x, area.top + area.height + size * 0.9);
                self.text(at, size, Anchor::Middle, text);
            } else {
                let y = area.top + area.height * (1.0 - share);
                if chart.up.grid {
                    self.grid((area.left, y), (area.left + area.width, y));
                }
                self.text((area.left - size * 0.5, y), size, Anchor::End, text);
            }
        }
        for (share, text) in second {
            let y = area.top + area.height * (1.0 - share);
            let x = area.left + area.width + size * 0.5;
            self.text((x, y), size, Anchor::Start, text);
        }
        if !chart.up.grid {
            // Без сетки остаётся линия, от которой растут столбцы.
            let (left, bottom) = (area.left, area.top + area.height);
            match is_lying {
                true => self.grid((left, area.top), (left, bottom)),
                false => self.grid((left, bottom), (left + area.width, bottom)),
            }
        }
        area
    }

    /// Подписи категорий через равные промежутки, чтобы они не слились.
    pub(super) fn names(
        &mut self,
        names: &[String],
        area: &Plot,
        size: f64,
        is_lying: bool,
        middle: &dyn Fn(usize) -> f64,
    ) {
        let length = if is_lying { area.height } else { area.width };
        let slot = length / names.len() as f64;
        let every = match is_lying {
            true => (size * 1.2 / slot).ceil().max(1.0) as usize,
            false => {
                let widest = widest(names.iter().map(String::as_str), size);
                let room = widest.min(area.width / 4.0);
                (room / slot).ceil().max(1.0) as usize
            }
        };
        for (index, name) in names.iter().enumerate().step_by(every) {
            let (at, anchor, room) = match is_lying {
                true => (
                    (area.left - size * 0.5, middle(index)),
                    Anchor::End,
                    f64::MAX,
                ),
                false => (
                    (middle(index), area.top + area.height + size),
                    Anchor::Middle,
                    (slot * every as f64).max(estimate("…", size) * 3.0),
                ),
            };
            self.text(at, size, anchor, fit(name.clone(), room, size));
        }
    }
}
