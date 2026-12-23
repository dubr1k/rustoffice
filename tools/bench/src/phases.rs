//! Фазы кадра с учётом повторных проходов egui до вывода изображения.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use ro_desktop::FramePhase;

use crate::{measure::Samples, steps::Probe};

const QUEUE: usize = 0;
const PREPARE: usize = 1;
const DRAW: usize = 2;
const APPLY: usize = 3;
const OUTPUT: usize = 4;
const COUNT: usize = 5;

struct Frame {
    probe: Probe,
    since: Instant,
    phase: usize,
    elapsed: [Duration; COUNT],
}

impl Frame {
    fn new(probe: Probe, since: Instant) -> Self {
        Self {
            probe,
            since,
            phase: QUEUE,
            elapsed: [Duration::ZERO; COUNT],
        }
    }

    fn advance(&mut self, next: usize, now: Instant) {
        self.elapsed[self.phase] += now - self.since;
        self.phase = next;
        self.since = now;
    }
}

#[derive(Default)]
pub struct Phases {
    samples: HashMap<Probe, [Samples; COUNT]>,
    current: Option<Frame>,
}

impl Phases {
    pub fn begin(&mut self, probe: Option<Probe>) {
        self.current = probe.map(|probe| Frame::new(probe, Instant::now()));
    }

    pub fn enter(&mut self, phase: FramePhase) {
        if let Some(frame) = &mut self.current {
            let next = match phase {
                FramePhase::Prepare => PREPARE,
                FramePhase::Draw => DRAW,
                FramePhase::Apply => APPLY,
            };
            frame.advance(next, Instant::now());
        }
    }

    pub fn leave(&mut self) {
        if let Some(frame) = &mut self.current {
            frame.advance(OUTPUT, Instant::now());
        }
    }

    pub fn finish(&mut self) {
        if let Some(mut frame) = self.current.take() {
            frame.advance(OUTPUT, Instant::now());
            let samples = self.samples.entry(frame.probe).or_default();
            for (bucket, time) in samples.iter_mut().zip(frame.elapsed) {
                bucket.add(time);
            }
        }
    }

    pub fn report(&self) {
        eprintln!(
            "p95 кадра, мс: до ui / подготовка / построение интерфейса / применение команд / вывод и ожидание"
        );
        let mut rows: Vec<_> = self.samples.iter().collect();
        rows.sort_by_key(|(probe, _)| format!("{probe:?}"));
        for (probe, samples) in rows {
            let [queue, prepare, draw, apply, output] =
                samples.each_ref().map(|sample| sample.percentile(0.95));
            eprintln!("{probe:?} {queue:.3} / {prepare:.3} / {draw:.3} / {apply:.3} / {output:.3}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_ui_passes_share_one_queue_and_include_the_gap_once() {
        let start = Instant::now();
        let mut frame = Frame::new(Probe::Switch, start);
        for (phase, ms) in [
            (PREPARE, 1),
            (DRAW, 3),
            (APPLY, 6),
            (OUTPUT, 10),
            (PREPARE, 15),
            (DRAW, 17),
            (APPLY, 20),
            (OUTPUT, 24),
            (OUTPUT, 30),
        ] {
            frame.advance(phase, start + Duration::from_millis(ms));
        }
        assert_eq!(frame.elapsed, [1, 4, 6, 8, 11].map(Duration::from_millis));
    }
}
