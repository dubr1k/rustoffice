//! Поток прокрутки по независимой шкале времени. Если приложение опоздало,
//! передаём все накопившиеся события в один кадр и считаем объединения.
use std::time::{Duration, Instant};

use egui::{Context, Event};
use ro_documents::DocumentKind;

use crate::measure::Samples;
use crate::steps::wheel;

const RATE: usize = 120;
const EVENTS: usize = RATE * 2;

fn due(elapsed: Duration) -> usize {
    (elapsed.as_nanos() * RATE as u128 / 1_000_000_000).min(EVENTS as u128) as usize
}

pub struct Motion {
    kind: DocumentKind,
    start: Instant,
    sent: usize,
    frames: usize,
    previous: Option<Instant>,
    intervals: Samples,
}

impl Motion {
    pub fn new(kind: DocumentKind) -> Self {
        Self {
            kind,
            start: Instant::now(),
            sent: 0,
            frames: 0,
            previous: None,
            intervals: Samples::default(),
        }
    }

    pub fn wake(&self, ctx: &Context) {
        let next = Duration::from_secs_f64((self.sent + 1) as f64 / RATE as f64);
        ctx.request_repaint_after(next.saturating_sub(self.start.elapsed()));
    }

    pub fn poll(&mut self, now: Instant) -> Option<Vec<Event>> {
        let elapsed = now - self.start;
        if self.sent == EVENTS {
            eprintln!(
                "120 Hz {:?}: {EVENTS} events / {} frames in {:.3} s, p50/p95/max {} ms",
                self.kind,
                self.frames,
                elapsed.as_secs_f64(),
                self.intervals
            );
            return None;
        }
        let count = due(elapsed);
        let mut events = Vec::new();
        if count > self.sent {
            for index in self.sent..count {
                events.extend(wheel(if index < RATE { 12.0 } else { -12.0 }));
            }
            self.sent = count;
            self.frames += 1;
            if let Some(previous) = self.previous.replace(now) {
                self.intervals.add(now - previous);
            }
        }
        Some(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_frames_receive_all_pending_events_exactly_once() {
        let mut run = Motion::new(DocumentKind::Writer);
        let at = run.start + Duration::from_millis(25);
        assert_eq!(run.poll(at).unwrap().len(), 3 * wheel(12.0).len());
        assert!(run.poll(at).unwrap().is_empty());
        assert_eq!(run.frames, 1);
        assert_eq!(due(Duration::from_secs(3)), EVENTS);
    }
}
