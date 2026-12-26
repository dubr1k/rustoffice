//! Быстрая прокрутка не должна запускать отдельную запись на каждый лист.
//! Во время работы окна список пишется в фоне; при выходе дожидаемся
//! последней записи и сохраняем ещё не отправленные изменения.

use super::{Library, place};
use crate::{app::App, jobs::Report, settings};
use ro_i18n::{Language, Phrase};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

struct Snapshot {
    path: PathBuf,
    library: Library,
    language: Language,
}

impl Snapshot {
    fn save(self) -> Result<(), String> {
        settings::store(&self.path, &self.library, self.language)
    }
}

#[derive(Default)]
pub(crate) struct Writes {
    after: Option<Instant>,
    pending: Option<Snapshot>,
    active: Option<Receiver<()>>,
}

impl Writes {
    pub(super) fn defer(&mut self) {
        self.after = Some(Instant::now() + Duration::from_millis(350));
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        if let Some(active) = self.active.take()
            && matches!(
                active.recv_timeout(Duration::from_secs(2)),
                Err(mpsc::RecvTimeoutError::Timeout)
            )
        {
            // Не начинаем вторую запись поверх зависшей.
            return;
        }
        if let Some(snapshot) = self.pending.take() {
            let _ = snapshot.save();
        }
    }
}

impl App {
    pub(crate) fn remember_files(&mut self) {
        let Some(folder) = self.folder.as_deref() else {
            return;
        };
        let shared = &mut self.shared;
        let writes = &mut shared.file_writes;
        if shared.stored_files != shared.library {
            shared.stored_files = shared.library.clone();
            writes.pending = Some(Snapshot {
                path: place(folder),
                library: shared.library.clone(),
                language: self.window.language,
            });
        }
        if shared.is_storing_files || writes.pending.is_none() {
            return;
        }
        if let Some(after) = writes.after
            && let Some(wait) = after.checked_duration_since(Instant::now())
        {
            shared.jobs.context().request_repaint_after(wait);
            return;
        }
        let Some(snapshot) = writes.pending.take() else {
            return;
        };
        writes.after = None;
        let (signal, done) = mpsc::channel();
        writes.active = Some(done);
        shared.is_storing_files = true;
        let title = Phrase::new("Недавние файлы", "Recent files");
        shared.jobs.start(title, None, move || {
            let result = snapshot.save();
            let _ = signal.send(());
            Report::Library(result)
        });
    }
}
