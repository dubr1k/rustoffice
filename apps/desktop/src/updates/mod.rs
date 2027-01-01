//! Один автомат обновлений на все окна. Установка только после штатного выхода.
mod changelog;
mod dialog;
mod download;
mod install;
mod notes;
mod release;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::Ordering::Relaxed, mpsc};
use std::time::{Duration, Instant};

use egui::Context;
use ro_i18n::Language;
use serde::{Deserialize, Serialize};

pub(crate) use self::changelog::Page;
use self::download::Progress;
use self::release::{Package, VERSION};

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Install,
    Download,
    #[default]
    #[serde(other)]
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Network,
    Invalid,
    Unsupported,
    Cancelled,
    Disk,
}

impl Failure {
    fn message(self, l: Language) -> &'static str {
        match self {
            Self::Network => l.pick("Не удалось получить файлы с GitHub. Повторите позже.", "Could not retrieve files from GitHub. Try again later."),
            Self::Invalid => l.pick("Не удалось проверить версию, контрольные суммы или целостность пакета. Установка заблокирована.", "Could not verify the version, checksums or package integrity. Installation blocked."),
            Self::Unsupported => l.pick("Для этой системы нет пакета.", "No package for this system."),
            Self::Cancelled => l.pick("Обновление отменено.", "Update cancelled."),
            Self::Disk => l.pick("Проверьте свободное место и доступ к папке обновлений.", "Check free space and access to the updates folder."),
        }
    }
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Current,
    Available(Package),
    Ready(Package, PathBuf),
    Failed(Failure),
}

struct Work {
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<State, Failure>>,
    size: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Updates {
    state: State,
    notes: notes::Notes,
    work: Option<Work>,
    next: Option<Instant>,
    install: bool,
    supported: Option<bool>,
}

impl Updates {
    fn supported(&mut self) -> bool {
        *self
            .supported
            .get_or_insert_with(|| install::target().is_some())
    }

    fn begin(&mut self, ctx: &Context, source: Option<(Package, PathBuf)>) {
        if self.work.is_some() {
            return;
        }
        self.install = false;
        self.state = State::Idle;
        self.next = Some(Instant::now() + Duration::from_secs(86400));
        let progress = Arc::new(Progress::default());
        let (send, result) = mpsc::channel();
        self.work = Some(Work {
            progress: progress.clone(),
            result,
            size: source.as_ref().map(|(p, _)| p.size),
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = match source {
                Some((pkg, folder)) => {
                    download::fetch(&pkg, &folder, &progress).map(|path| State::Ready(pkg, path))
                }
                None => download::check(VERSION, &progress)
                    .map(|pkg| pkg.map_or(State::Current, State::Available)),
            };
            let _ = send.send(outcome);
            ctx.request_repaint();
        });
    }

    fn fetch(&mut self, ctx: &Context, folder: Option<&Path>) {
        if let State::Available(pkg) = &self.state {
            if let Some(folder) = folder {
                self.begin(ctx, Some((pkg.clone(), folder.join("updates"))));
            } else {
                self.state = State::Failed(Failure::Disk);
            }
        }
    }

    fn cancel(&mut self) {
        self.install = false;
        if let Some(work) = self.work.take() {
            work.progress.cancel.store(true, Relaxed);
            self.state = State::Failed(Failure::Cancelled);
        }
    }

    // Не опрашиваем сеть при ручном режиме, включая первый запуск и старые профили.
    fn tick(&mut self, ctx: &Context, mode: Mode, folder: Option<&Path>) -> bool {
        if let Some(work) = &self.work {
            self.state = match work.result.try_recv() {
                Ok(result) => result.unwrap_or_else(State::Failed),
                Err(mpsc::TryRecvError::Disconnected) => State::Failed(Failure::Network),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(250));
                    return false;
                }
            };
            self.work = None;
            if let State::Available(pkg) = &self.state {
                self.notes.set_latest(Some(pkg));
            } else if matches!(self.state, State::Current) {
                self.notes.set_latest(None);
            }
            if mode != Mode::Manual && matches!(self.state, State::Available(_)) {
                self.fetch(ctx, folder);
            }
            if matches!(self.state, State::Ready(..)) {
                self.install = mode == Mode::Install && self.supported();
                return true;
            }
            return matches!(self.state, State::Failed(_));
        }
        if mode != Mode::Manual && !matches!(self.state, State::Ready(..)) {
            let wait = self
                .next
                .map(|at| at.saturating_duration_since(Instant::now()))
                .unwrap_or_default();
            if wait.is_zero() {
                self.begin(ctx, None);
            } else {
                ctx.request_repaint_after(wait);
            }
        }
        false
    }
}

impl crate::App {
    pub(crate) fn poll_updates(&mut self, ctx: &Context) {
        let mode = self.shared.settings.updates;
        if self.shared.updates.tick(ctx, mode, self.folder.as_deref())
            && self.updates_page.is_none()
        {
            let l = self.window.language;
            let text = match self.shared.updates.state {
                State::Failed(error) => error.message(l),
                _ if self.shared.updates.install => l.pick(
                    "RustOffice обновится при выходе. Отменить можно в «Обновлениях».",
                    "RustOffice will update on exit. Cancel in Updates.",
                ),
                _ => l.pick(
                    "Новая версия загружена. Откройте «Обновления RustOffice».",
                    "Download complete. Open RustOffice Updates.",
                ),
            };
            self.say(ctx, text.into());
        }
    }
}

impl Updates {
    pub(crate) fn finish(&mut self, l: Language) {
        if let State::Ready(pkg, path) = &self.state
            && self.install
            && let Err(error) = install::apply(pkg, path, l)
        {
            let text = l.pick("Не удалось установить обновление. Проверьте папку приложения и резервную копию. Архив сохранён.", "Update failed. Check the application folder and backup. The archive is saved.");
            rfd::MessageDialog::new()
                .set_title("RustOffice")
                .set_level(rfd::MessageLevel::Error)
                .set_description(format!("{text}\n{}\n{error}", path.display()))
                .show();
        }
        self.cancel();
    }
}
