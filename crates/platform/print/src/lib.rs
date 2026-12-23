//! Список принтеров и печать готового PDF средствами системы.
//!
//! Linux и macOS получают сам файл через CUPS. В Windows принтеру передаются
//! нарисованные страницы: печатать PDF сама система не умеет.

#[cfg(not(windows))]
mod cups;
mod error;
#[cfg(windows)]
#[allow(unsafe_code)]
mod gdi;
mod paper;

use std::sync::Arc;

use ro_tasks::Cancel;

pub use error::PrintError;
pub use paper::Paper;

#[cfg(not(windows))]
use cups as system;
#[cfg(windows)]
use gdi as system;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printer {
    /// Имя, под которым принтер знает система.
    pub name: String,
    pub is_default: bool,
}

/// Печать на двух сторонах листа.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sides {
    #[default]
    One,
    /// Лист переворачивают по длинному краю, как книгу.
    LongEdge,
    /// По короткому краю, как блокнот.
    ShortEdge,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub printer: String,
    /// Название в очереди печати.
    pub title: String,
    pub pdf: Arc<[u8]>,
    /// Размер первой страницы в пунктах. По нему выбирается бумага.
    pub size: (f32, f32),
    pub copies: u16,
    pub sides: Sides,
}

impl Job {
    pub const MAX_COPIES: u16 = 999;
}

/// Принтеры системы. Поиск в сети может занять несколько секунд.
pub fn printers() -> Result<Vec<Printer>, PrintError> {
    system::printers()
}

/// Ставит документ в очередь печати. Дальше за ним следит система.
pub fn print(job: &Job, cancel: &Cancel) -> Result<(), PrintError> {
    cancel.check()?;
    if !(1..=Job::MAX_COPIES).contains(&job.copies) {
        return Err(PrintError::Copies);
    }
    system::print(job, cancel)
}
