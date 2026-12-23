//! Запись звука с микрофона, проигрывание звука и видео средствами системы.
//!
//! Микрофон включается только явным вызовом [`Recorder::start`] и выключается
//! вместе с записью. Звук остаётся в памяти, дальше им распоряжается
//! вызывающий.

mod error;
mod playback;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
#[path = "player/macos.rs"]
mod player;
#[cfg(windows)]
#[allow(unsafe_code)]
#[path = "player/windows.rs"]
mod player;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "player/linux.rs"]
mod player;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
#[path = "recorder/macos.rs"]
mod recorder;
#[cfg(windows)]
#[allow(unsafe_code)]
#[path = "recorder/windows.rs"]
mod recorder;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "recorder/linux.rs"]
mod recorder;
mod sound;
mod wave;

use std::path::Path;

pub use error::MediaError;
pub use playback::{Frame, Player, State};
pub use sound::Sound;

/// Дольше записывать нельзя: звук хранится в памяти целиком.
pub const LONGEST_MINUTES: usize = 60;

/// Идущая запись. Если её бросить, микрофон выключится, а звук пропадёт.
pub struct Recorder(recorder::Recorder);

impl Recorder {
    /// Включает микрофон, выбранный в системе. `folder` — закрытая от других
    /// пользователей папка для временного файла: в macOS система пишет только
    /// в файл.
    pub fn start(folder: &Path) -> Result<Self, MediaError> {
        recorder::Recorder::start(folder).map(Self)
    }

    /// Выключает микрофон. Начало звука совпадает с вызовом [`Self::start`].
    pub fn finish(self) -> Result<Sound, MediaError> {
        self.0.finish()
    }
}
