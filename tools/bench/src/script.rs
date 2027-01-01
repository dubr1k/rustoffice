//! Исполнение сценария по кадрам.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Context, Event};
use ro_desktop::App;
use ro_documents::DocumentKind;

use crate::measure::{Samples, memory, processor};
use crate::run::Plan;
use crate::steps::{Probe, Step, next_tab, scenario};

/// Сколько ждать открытия документов.
const PATIENCE: Duration = Duration::from_secs(120);

struct Active {
    since: Instant,
    /// Сколько кадров осталось до конца шага.
    frames: u32,
    probe: Option<Probe>,
}

struct Idle {
    until: Instant,
    frames: u32,
    processor: Option<Duration>,
    is_measured: bool,
}

pub struct Script {
    steps: std::vec::IntoIter<Step>,
    waiting: Option<Step>,
    active: Option<Active>,
    idle: Option<Idle>,
    started: Instant,
    calls: u64,
    /// Когда показано пустое окно и когда открылись документы.
    first: Duration,
    opened: Duration,
    memory: Option<(u64, u64)>,
    rested: Option<(u32, Option<Duration>)>,
    samples: HashMap<Probe, Samples>,
    revisions: HashMap<DocumentKind, Vec<u64>>,
    kinds: Vec<DocumentKind>,
    motion: Option<crate::motion::Motion>,
    pub paced: bool,
    zoom_ok: bool,
    pub marker: Option<crate::marker::Marker>,
}

impl Script {
    pub fn new(plan: &Plan) -> Self {
        Self {
            steps: scenario(&plan.kinds).into_iter(),
            waiting: None,
            active: None,
            idle: None,
            started: plan.started,
            calls: 0,
            first: Duration::ZERO,
            opened: Duration::ZERO,
            memory: None,
            rested: None,
            samples: HashMap::new(),
            revisions: HashMap::new(),
            kinds: plan.kinds.clone(),
            motion: None,
            paced: false,
            zoom_ok: true,
            marker: None,
        }
    }

    /// Начало обработки следующего кадра. Возвращает его события
    /// или `None`, когда сценарий закончен.
    pub fn before(&mut self, app: &App) -> Option<Vec<Event>> {
        let now = Instant::now();
        self.calls += 1;
        // Первый кадр передан графическому движку, показ измеряется отдельно.
        if self.calls == 2 {
            self.first = now - self.started;
        }
        if let Some(run) = &mut self.motion {
            self.zoom_ok &= app
                .window()
                .active()
                .is_some_and(|tab| run.check_zoom(tab.zoom()));
            if let Some(events) = run.poll(now) {
                if !events.is_empty()
                    && let Some(marker) = &mut self.marker
                {
                    marker.begin(run.probe(), events.len() / 2);
                }
                return Some(events);
            }
            self.motion = None;
        }
        if let Some(idle) = &mut self.idle {
            if now < idle.until {
                idle.frames += 1;
                return Some(Vec::new());
            }
            if idle.is_measured {
                // Завершённые потоки уходят из суммы, поэтому разность насыщается.
                let spent = processor().zip(idle.processor);
                let spent = spent.map(|(now, then)| now.saturating_sub(then));
                self.rested = Some((idle.frames, spent));
            }
            self.idle = None;
        }
        if let Some(active) = &mut self.active {
            active.frames -= 1;
            if active.frames > 0 {
                return Some(Vec::new());
            }
            if let Some(probe) = active.probe {
                let samples = self.samples.entry(probe).or_default();
                samples.add(now - active.since);
            }
            self.active = None;
        }
        loop {
            let step = self.waiting.take().or_else(|| self.steps.next())?;
            if let Some(events) = self.begin(step, app) {
                return Some(events);
            }
        }
    }

    /// Выполняет шаг. `None` означает, что кадр для него не нужен.
    fn begin(&mut self, step: Step, app: &App) -> Option<Vec<Event>> {
        let window = app.window();
        match step {
            Step::Open(count) => {
                assert!(self.started.elapsed() < PATIENCE, "документы не открылись");
                if window.tabs().len() < count {
                    self.waiting = Some(Step::Open(count));
                    return Some(Vec::new());
                }
                self.opened = self.started.elapsed();
                None
            }
            Step::Find(kind) => {
                if window.active()?.document.kind() == kind {
                    return None;
                }
                self.waiting = Some(Step::Find(kind));
                Some(next_tab())
            }
            Step::Act(probe, events, frames) => {
                if let Some(probe @ Probe::Input(_)) = probe
                    && let Some(marker) = &mut self.marker
                {
                    marker.begin(probe, 1);
                }
                self.active = Some(Active {
                    since: Instant::now(),
                    frames,
                    probe,
                });
                Some(events)
            }
            Step::Motion(kind) if self.paced => {
                self.motion = Some(crate::motion::Motion::new(kind, None));
                Some(Vec::new())
            }
            Step::Pinch(kind) if self.marker.is_some() => {
                self.motion = Some(crate::motion::Motion::new(
                    kind,
                    Some(window.active()?.zoom()),
                ));
                Some(Vec::new())
            }
            Step::Pinch(_) | Step::Motion(_) => None,
            Step::Settle(time) => Some(self.pause(time, false)),
            Step::Rest(time) => {
                self.memory = memory();
                Some(self.pause(time, true))
            }
            Step::Count(kind) => {
                let revision = window.active()?.document.revision().value();
                self.revisions.entry(kind).or_default().push(revision);
                None
            }
        }
    }

    fn pause(&mut self, time: Duration, is_measured: bool) -> Vec<Event> {
        self.idle = Some(Idle {
            until: Instant::now() + time,
            frames: 0,
            processor: processor(),
            is_measured,
        });
        Vec::new()
    }

    /// Просит следующий кадр. В простое окно решает само.
    pub fn after(&self, ctx: &Context) {
        if let Some(run) = &self.motion {
            run.wake(ctx);
            return;
        }
        match self.is_resting() {
            true => ctx.request_repaint_after(self.rest_left()),
            false => ctx.request_repaint(),
        }
    }

    pub fn probe(&self) -> Option<Probe> {
        self.motion
            .as_ref()
            .map(crate::motion::Motion::probe)
            .or_else(|| self.active.as_ref()?.probe)
    }

    pub fn is_resting(&self) -> bool {
        self.idle.is_some()
    }

    pub fn rest_left(&self) -> Duration {
        let idle = self.idle.as_ref();
        idle.map_or(Duration::ZERO, |idle| {
            idle.until.saturating_duration_since(Instant::now())
        })
    }

    /// Печатает строки таблицы. `false` означает, что правки не дошли до
    /// документа и время ввода ничего не говорит.
    pub fn report(&self) -> bool {
        let mut is_valid = self.zoom_ok;
        if let Some(marker) = &self.marker {
            is_valid &= marker.report(&self.kinds);
        }
        let empty = Samples::default();
        let sample = |probe| self.samples.get(&probe).unwrap_or(&empty);
        // Замер в конце прогона не заменяет пропущенный замер после открытия.
        let memory = match (self.memory, memory()) {
            (Some((opened, _)), Some((_, peak))) => format!("{opened} / {peak}"),
            (Some((opened, _)), None) => format!("{opened} / —"),
            (None, Some((_, peak))) => format!("— / {peak}"),
            (None, None) => "—".to_owned(),
        };
        let rest = self.rested.map_or("—".to_owned(), |(frames, spent)| {
            let spent = spent.map_or("—".to_owned(), |spent| spent.as_millis().to_string());
            format!("{frames}, {spent}")
        });
        let shown = format!("{} / {}", self.first.as_millis(), self.opened.as_millis());
        for kind in &self.kinds {
            let scroll = sample(Probe::Scroll(*kind));
            eprintln!(
                "Scroll {kind:?}: >8.33 ms {:.0} %, >12.5 ms {:.0} %",
                scroll.over(1000.0 / 120.0),
                scroll.over(12.5)
            );
            let edits = self.revisions.get(kind).map_or(0, |found| {
                found.last().unwrap_or(&0) - found.first().unwrap_or(&0)
            });
            is_valid &= edits > 0 || *kind == DocumentKind::Pdf;
            println!(
                "| {} | {} | {shown} | {} | {edits} | {scroll} | {:.0} % | {memory} | {rest} |",
                kind.name().get(ro_i18n::Language::Russian),
                self.kinds.len(),
                sample(Probe::Input(*kind)),
                scroll.late(),
            );
        }
        if self.kinds.len() > 1 {
            println!(
                "\nПереключение вкладок p50 / p95 / макс, мс: {}",
                sample(Probe::Switch)
            );
        }
        is_valid
    }
}
