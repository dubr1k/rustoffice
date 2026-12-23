//! Отмена долгих действий: распознавания, пакетов и запросов к моделям.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Просьба остановиться. Копии связаны: отмена видна каждой из них.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

/// Действие остановлено по просьбе пользователя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Проверка между шагами: `cancel.check()?`.
    pub fn check(&self) -> Result<(), Cancelled> {
        if self.is_cancelled() {
            Err(Cancelled)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_copy_sees_the_request() {
        let cancel = Cancel::new();
        let copy = cancel.clone();
        assert_eq!(copy.check(), Ok(()));
        cancel.cancel();
        assert_eq!(copy.check(), Err(Cancelled));
        assert!(!Cancel::new().is_cancelled());
    }
}
