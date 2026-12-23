//! Выборки времени и расход ресурсов процесса.

use std::fmt;
use std::time::Duration;

/// Кадр дольше этого на экране 60 Гц пропускает обновление.
const FRAME: f64 = 1000.0 / 60.0;

/// Длительности в миллисекундах.
#[derive(Debug, Default)]
pub struct Samples(Vec<f64>);

impl Samples {
    pub fn add(&mut self, time: Duration) {
        let at = time.as_secs_f64() * 1000.0;
        let place = self.0.partition_point(|known| *known < at);
        self.0.insert(place, at);
    }

    /// Наименьшее значение, не меньше которого такая доля выборки.
    pub fn percentile(&self, share: f64) -> f64 {
        let place = (self.0.len() as f64 * share).ceil() as usize;
        let place = place.clamp(1, self.0.len().max(1)) - 1;
        self.0.get(place).copied().unwrap_or(f64::NAN)
    }

    /// Доля кадров, не успевающих к обновлению экрана, в процентах.
    pub fn late(&self) -> f64 {
        self.over(FRAME)
    }

    pub fn over(&self, budget_ms: f64) -> f64 {
        let late = self.0.len() - self.0.partition_point(|time| *time <= budget_ms);
        100.0 * late as f64 / self.0.len().max(1) as f64
    }
}

impl fmt::Display for Samples {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [half, most, all] = [0.5, 0.95, 1.0].map(|share| self.percentile(share));
        write!(f, "{half:.1} / {most:.1} / {all:.1}")
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{memory, processor};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{memory, processor};

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn memory() -> Option<(u64, u64)> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn processor() -> Option<Duration> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_process_counters_are_available() {
        let start = processor().expect("время ЦП");
        let (current, peak) = memory().expect("память процесса");
        assert!(current > 0 && peak >= current);
        assert!(processor().expect("повторный замер ЦП") >= start);
    }

    #[test]
    fn checks_strict_and_double_frame_budgets() {
        let mut times = Samples::default();
        for micros in [8000, 8333, 8400, 17000] {
            times.add(Duration::from_micros(micros));
        }
        assert_eq!(times.over(1000.0 / 120.0), 50.0);
        assert_eq!(times.late(), 25.0);
    }

    #[test]
    fn percentiles_use_real_samples() {
        let mut samples = Samples::default();
        for time in (1..=100).rev() {
            samples.add(Duration::from_millis(time));
        }
        assert_eq!(samples.percentile(0.5), 50.0);
        assert_eq!(samples.percentile(0.95), 95.0);
        assert_eq!(samples.percentile(1.0), 100.0);
        assert_eq!(samples.late(), 84.0);
        assert!(Samples::default().percentile(0.5).is_nan());
    }
}
