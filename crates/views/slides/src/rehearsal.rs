//! Репетиция показа: сколько времени докладчик проводит на каждом слайде.

use egui::{Align2, Area, Frame, Order, Rect, RichText, Ui, vec2};
use ro_i18n::Language;
use ro_slides::{Presentation, SlideId, Timing};
use ro_view_kit::{Icon, icon_button};

use crate::presenter::spoken;

/// Время одного места показа.
#[derive(Debug, Clone, PartialEq)]
struct Stop {
    place: usize,
    slide: SlideId,
    /// Время всех посещений в миллисекундах.
    time: f64,
    /// Когда начались шаги анимации, считая от появления слайда.
    steps: Vec<f64>,
    /// Начало и конец каждого отрезка этого времени.
    spans: Vec<(f64, f64)>,
}

/// Время слайда и когда оно прошло.
#[derive(Debug, Clone, PartialEq)]
pub struct Take {
    pub timing: Timing,
    /// Отрезки в миллисекундах того времени, по которому шёл показ.
    pub spans: Vec<(f64, f64)>,
}

/// Идущая репетиция. Время задаёт вызывающий, в миллисекундах.
#[derive(Debug, Clone, Default)]
pub(crate) struct Rehearsal {
    stops: Vec<Stop>,
    current: Option<usize>,
    /// Время, число шагов и отрезков места до его последнего посещения.
    before: (f64, usize, usize),
    /// С какого времени идёт отсчёт. `None` — пауза.
    since: Option<f64>,
    /// Вместе с показом записывается голос.
    is_voiced: bool,
}

/// Что выбрано на панели репетиции.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    Next,
    Pause,
    Repeat,
    End,
}

impl Rehearsal {
    pub fn new(is_voiced: bool) -> Self {
        Self {
            is_voiced,
            ..Self::default()
        }
    }

    /// Сообщает, какой слайд показан.
    pub fn enter(&mut self, place: usize, slide: SlideId, now: f64) {
        let known = |stop: &Stop| (stop.place, stop.slide) == (place, slide);
        if self.current.is_some_and(|at| known(&self.stops[at])) {
            return;
        }
        let is_paused = self.current.is_some() && self.since.is_none();
        self.settle(now);
        let at = self.stops.iter().position(known).unwrap_or_else(|| {
            self.stops.push(Stop {
                place,
                slide,
                time: 0.0,
                steps: Vec::new(),
                spans: Vec::new(),
            });
            self.stops.len() - 1
        });
        self.current = Some(at);
        let own = &self.stops[at];
        self.before = (own.time, own.steps.len(), own.spans.len());
        self.since = (!is_paused).then_some(now);
    }

    /// Начался следующий шаг анимации.
    pub fn step(&mut self, now: f64) {
        self.settle(now);
        if let Some(stop) = self.current.map(|at| &mut self.stops[at]) {
            stop.steps.push(stop.time);
        }
    }

    /// Прибавляет прошедшее к времени слайда.
    fn settle(&mut self, now: f64) {
        let Some(since) = &mut self.since else {
            return;
        };
        let span = (*since, now.max(*since));
        *since = now;
        if let Some(stop) = self.current.map(|at| &mut self.stops[at]) {
            stop.time += span.1 - span.0;
            stop.spans.push(span);
        }
    }

    pub fn toggle(&mut self, now: f64) {
        self.settle(now);
        self.since = self.since.is_none().then_some(now);
    }

    /// Забывает последнее посещение слайда.
    pub fn repeat(&mut self, now: f64) {
        self.settle(now);
        if let Some(stop) = self.current.map(|at| &mut self.stops[at]) {
            let (time, steps, spans) = self.before;
            stop.time = time;
            stop.steps.truncate(steps);
            stop.spans.truncate(spans);
        }
        self.since = Some(now);
    }

    pub fn is_paused(&self) -> bool {
        self.since.is_none()
    }

    /// Время текущего слайда и всего показа.
    pub fn times(&self, now: f64) -> (f64, f64) {
        let running = self.since.map_or(0.0, |since| (now - since).max(0.0));
        let own = self.current.map_or(0.0, |at| self.stops[at].time);
        let total: f64 = self.stops.iter().map(|stop| stop.time).sum();
        (own + running, total + running)
    }

    /// Время слайдов без их переходов. С голосом переход не вычитается: речь
    /// при показе начнётся после него. Слайд, который показали в нескольких
    /// местах, получает самое долгое.
    pub fn finish(mut self, model: &Presentation, now: f64) -> Vec<Take> {
        self.settle(now);
        let mut output: Vec<Take> = Vec::new();
        for stop in self.stops {
            let slide = model.slide(stop.slide).ok();
            let own = slide.and_then(|slide| slide.transition.as_ref());
            let own = own.filter(|own| own.kind.is_some() && !self.is_voiced);
            let passage = own.map_or(0.0, |own| f64::from(own.duration));
            let whole = |time: f64| (time - passage).max(0.0).round() as u32;
            let take = Take {
                timing: Timing {
                    slide: stop.slide,
                    time: whole(stop.time),
                    steps: stop.steps.iter().map(|time| whole(*time)).collect(),
                },
                spans: stop.spans,
            };
            let mut known = output.iter_mut();
            match known.find(|known| known.timing.slide == stop.slide) {
                Some(known) if known.timing.time >= take.timing.time => {}
                Some(known) => *known = take,
                None => output.push(take),
            }
        }
        output
    }

    /// Панель поверх слайда.
    pub fn bar(&self, ui: &Ui, language: Language, screen: Rect, now: f64) -> Option<Press> {
        let mut press = None;
        let (own, total) = self.times(now);
        // Секунды идут, даже когда на слайде ничего не меняется.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
        let area = Area::new(ui.scope_id().with("rehearsal"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_TOP, vec2(16.0, 16.0))
            .constrain_to(screen);
        area.show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.is_voiced {
                        let title = match self.is_paused() {
                            true => language.pick("Голос не пишется", "Voice is off"),
                            false => language.pick("● Запись", "● Recording"),
                        };
                        ui.colored_label(ui.visuals().error_fg_color, title);
                    }
                    let title = language.pick("Дальше", "Next");
                    if icon_button(ui, Icon::ChevronRight, title, true).clicked() {
                        press = Some(Press::Next);
                    }
                    let (icon, title) = match self.is_paused() {
                        true => (Icon::Play, language.pick("Продолжить", "Resume")),
                        false => (Icon::Stop, language.pick("Пауза", "Pause")),
                    };
                    if icon_button(ui, icon, title, true).clicked() {
                        press = Some(Press::Pause);
                    }
                    ui.label(RichText::new(spoken(own)).size(20.0).strong())
                        .on_hover_text(language.pick("Время слайда", "Slide time"));
                    let title = language.pick("Повторить слайд", "Repeat the slide");
                    if icon_button(ui, Icon::Undo, title, true).clicked() {
                        press = Some(Press::Repeat);
                    }
                    ui.label(RichText::new(spoken(total)).size(16.0))
                        .on_hover_text(language.pick("Время показа", "Show time"));
                    let title = match self.is_voiced {
                        true => language.pick("Закончить запись", "End the recording"),
                        false => language.pick("Закончить репетицию", "End the rehearsal"),
                    };
                    if icon_button(ui, Icon::Close, title, true).clicked() {
                        press = Some(Press::End);
                    }
                });
            });
        });
        press
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: SlideId = SlideId(256);
    const SECOND: SlideId = SlideId(257);

    #[test]
    fn time_of_every_visit_is_added_and_pause_is_not() {
        let mut own = Rehearsal::default();
        own.enter(0, FIRST, 1000.0);
        own.step(1500.0);
        own.toggle(2000.0);
        own.toggle(9000.0);
        own.enter(1, SECOND, 9500.0);
        assert_eq!(own.times(10_000.0), (500.0, 2000.0));
        own.enter(0, FIRST, 10_000.0);
        own.repeat(20_000.0);
        assert_eq!(own.times(20_100.0), (1600.0, 2100.0));
        let timings = own.finish(&Presentation::default(), 20_100.0);
        // Повтор забывает и отрезок последнего посещения, а не прежние.
        let first = vec![(1000.0, 1500.0), (1500.0, 2000.0), (9000.0, 9500.0)];
        assert_eq!(timings[0].spans[..3], first);
        assert_eq!(timings[0].spans[3..], [(20_000.0, 20_100.0)]);
        let expected = [(FIRST, 1600, vec![500]), (SECOND, 500, vec![])];
        let timings = timings.into_iter();
        let timings: Vec<_> = timings
            .map(|own| own.timing)
            .map(|own| (own.slide, own.time, own.steps))
            .collect();
        assert_eq!(timings, expected);
    }

    #[test]
    fn slide_shown_twice_keeps_the_longest_time() {
        let mut own = Rehearsal::default();
        own.enter(0, FIRST, 0.0);
        own.enter(1, FIRST, 3000.0);
        let timings = own.finish(&Presentation::default(), 4000.0);
        assert_eq!((timings.len(), timings[0].timing.time), (1, 3000));
    }
}
