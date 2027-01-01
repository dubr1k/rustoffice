//! Поток прокрутки по независимой шкале времени. Если приложение опоздало,
//! передаём все накопившиеся события в один кадр и считаем объединения.
use std::time::{Duration, Instant};

use egui::{Context, Event};
use ro_documents::DocumentKind;

use crate::measure::Samples;
use crate::steps::{CENTER, Probe, wheel};

const RATE: usize = 120;
pub const EVENTS: usize = RATE * 2;

fn due(elapsed: Duration) -> usize {
    (elapsed.as_nanos() * RATE as u128 / 1_000_000_000).min(EVENTS as u128) as usize
}

pub struct Motion {
    kind: DocumentKind,
    zoom: Option<(f32, f32)>,
    start: Instant,
    sent: usize,
    frames: usize,
    previous: Option<Instant>,
    intervals: Samples,
}

impl Motion {
    pub fn new(kind: DocumentKind, zoom: Option<f32>) -> Self {
        Self {
            kind,
            zoom: zoom.map(|start| (start, start)),
            start: Instant::now(),
            sent: 0,
            frames: 0,
            previous: None,
            intervals: Samples::default(),
        }
    }

    pub fn probe(&self) -> Probe {
        if self.zoom.is_some() {
            Probe::Pinch(self.kind)
        } else {
            Probe::Paced(self.kind)
        }
    }

    /// Здесь наблюдаем состояние вкладки, включая эффект объединённых событий.
    pub fn check_zoom(&mut self, current: f32) -> bool {
        let Some((start, peak)) = &mut self.zoom else {
            return true;
        };
        *peak = peak.max(current);
        if self.sent < EVENTS {
            return true;
        }
        eprintln!(
            "zoom {:?}: {start:.6} → {peak:.6} → {current:.6}",
            self.kind
        );
        *peak > *start && (current - *start).abs() < 0.0001
    }

    pub fn wake(&self, ctx: &Context) {
        let next = Duration::from_secs_f64((self.sent + 1) as f64 / RATE as f64);
        ctx.request_repaint_after(next.saturating_sub(self.start.elapsed()));
    }

    pub fn poll(&mut self, now: Instant) -> Option<Vec<Event>> {
        let elapsed = now - self.start;
        if self.sent == EVENTS {
            eprintln!(
                "120 Hz {}{:?}: {EVENTS} events / {} frames in {:.3} s, p50/p95/max {} ms",
                if self.zoom.is_some() { "Zoom " } else { "" },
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
                if self.zoom.is_some() {
                    // Один проход 100 → 160 → 100 %, без ступени в точке разворота.
                    let factor = 1.6_f32.powf(1.0 / RATE as f32);
                    events.extend([
                        Event::PointerMoved(CENTER),
                        Event::Zoom(if index < RATE { factor } else { factor.recip() }),
                    ]);
                } else {
                    events.extend(wheel(if index < RATE { 12.0 } else { -12.0 }));
                }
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
        let mut run = Motion::new(DocumentKind::Writer, None);
        let at = run.start + Duration::from_millis(25);
        assert_eq!(run.poll(at).unwrap().len(), 3 * wheel(12.0).len());
        assert!(run.poll(at).unwrap().is_empty());
        assert_eq!(run.frames, 1);
        assert_eq!(due(Duration::from_secs(3)), EVENTS);
    }

    #[test]
    fn pinch_delivers_both_halves_even_when_the_clock_jumps() {
        let mut run = Motion::new(DocumentKind::Writer, Some(1.));
        let mut zoom = 1.;
        for (second, target) in [(1, 1.6), (2, 1.)] {
            let at = run.start + Duration::from_secs(second);
            let events = run.poll(at).unwrap();
            let mut count = 0;
            for event in events {
                if let Event::Zoom(delta) = event {
                    zoom *= delta;
                    count += 1;
                }
            }
            assert_eq!(count, RATE);
            assert!((zoom - target).abs() < 0.00002);
            assert!(run.check_zoom(zoom));
        }
        assert!(run.poll(run.start + Duration::from_secs(3)).is_none());
    }

    #[test]
    fn unchanged_zoom_does_not_count_as_a_successful_gesture() {
        let mut run = Motion::new(DocumentKind::Pdf, Some(1.));
        run.poll(run.start + Duration::from_secs(2)).unwrap();
        assert!(!run.check_zoom(1.));
    }
}
