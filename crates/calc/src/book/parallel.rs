//! Вычисление независимых формул в нескольких потоках. Книга при этом только
//! читается, результаты записывает вызывающий в прежнем порядке.

use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::Book;
use crate::address::CellKey;
use crate::eval::Outcome;

/// Сколько формулы считаются подряд, прежде чем подключить другие потоки.
/// Обычная правка заканчивается раньше.
pub(super) const PATIENCE: Duration = Duration::from_millis(2);
/// Сколько результатов ждут записи одновременно.
pub(super) const CHUNK: usize = 4096;

impl Book {
    /// Результаты формул в порядке `keys`.
    pub(super) fn evaluate_many(&self, keys: &[CellKey], stack: usize) -> Vec<Outcome> {
        // Одно ядро остаётся окну и системе.
        let cores = std::thread::available_parallelism().map_or(1, NonZero::get);
        let count = cores.saturating_sub(1).clamp(1, keys.len().max(1));
        let next = AtomicUsize::new(0);
        let work = || {
            let mut output = Vec::new();
            loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(key) = keys.get(at) else {
                    return output;
                };
                output.push((at, self.evaluate(*key)));
            }
        };
        let mut output = std::thread::scope(|scope| {
            // Если поток не запустился, его долю возьмут остальные.
            let spawn = |_| {
                let thread = std::thread::Builder::new().name("calc".into());
                thread.stack_size(stack).spawn_scoped(scope, work).ok()
            };
            let threads: Vec<_> = (1..count).filter_map(spawn).collect();
            let mut output = work();
            for thread in threads {
                match thread.join() {
                    Ok(own) => output.extend(own),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            output
        });
        output.sort_unstable_by_key(|(at, _)| *at);
        output.into_iter().map(|(_, outcome)| outcome).collect()
    }
}
