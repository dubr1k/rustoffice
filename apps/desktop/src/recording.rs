//! Вставка звука и видео и их проигрывание программой системы.

use std::fs::DirBuilder;
use std::path::{Path, PathBuf};

use rfd::AsyncFileDialog;
use ro_documents::{DocumentError, OpenDocument, read_recording};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_shell::actions::{self, PicturePlace};
use ro_shell::{TabId, Target};
use ro_slides::{Presentation, Recording, ShapeId, SlideId, Track};

use crate::app::App;
use crate::dialogs::Question;
use crate::jobs::{Report, wait};

/// Расширения для системного окна выбора. Вид записи всё равно определяется
/// по содержимому.
const EXTENSIONS: [&str; 11] = [
    "mp4", "m4v", "mov", "avi", "wmv", "webm", "mp3", "m4a", "wav", "wma", "mpeg",
];

/// Место новой записи, выбранное до открытия системного окна.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub target: Target,
    pub slide: SlideId,
    /// Имя выбранного файла.
    pub name: String,
}

/// Записи, вынутые из презентаций для проигрывателя. Папка исчезает вместе с
/// окном.
#[derive(Default)]
pub struct Extracted {
    folder: Option<PathBuf>,
    count: usize,
}

impl Extracted {
    /// Кладёт запись в закрытую от других пользователей папку.
    pub(crate) fn put(&mut self, recording: &Recording) -> std::io::Result<PathBuf> {
        let folder = self.folder()?;
        self.count += 1;
        let name = format!("{}.{}", self.count, recording.media.extension);
        let path = folder.join(name);
        std::fs::write(&path, &recording.media.bytes)?;
        Ok(path)
    }

    /// Закрытая папка. Появляется при первой надобности.
    pub(crate) fn folder(&mut self) -> std::io::Result<PathBuf> {
        Ok(match &self.folder {
            Some(folder) => folder.clone(),
            None => {
                let mut mark = [0_u8; 8];
                getrandom::fill(&mut mark).map_err(|_| std::io::ErrorKind::Other)?;
                let name = format!("rustoffice-media-{:016x}", u64::from_ne_bytes(mark));
                let folder = std::env::temp_dir().join(name);
                private().create(&folder)?;
                self.folder = Some(folder.clone());
                folder
            }
        })
    }
}

/// Папка только для владельца. В Windows временная папка и так своя у каждого
/// пользователя.
#[cfg(unix)]
fn private() -> DirBuilder {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    builder
}

#[cfg(not(unix))]
fn private() -> DirBuilder {
    DirBuilder::new()
}

impl Drop for Extracted {
    fn drop(&mut self) {
        if let Some(folder) = &self.folder {
            // Проигрыватель может ещё держать файл. Тогда его уберёт система.
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

impl App {
    pub(crate) fn pick_recording(&mut self) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let Some(PicturePlace::Slide(slide)) = actions::picture_place(&tab.document) else {
            return;
        };
        let target = tab.target();
        let language = self.window.language;
        let limit = self.options().limits.max_file_bytes;
        let picked = AsyncFileDialog::new()
            .set_title(language.pick("Вставить звук или видео", "Insert audio or video"))
            .add_filter(
                language.pick("Звук и видео", "Audio and video"),
                &EXTENSIONS,
            )
            .pick_file();
        let title = Phrase::new("Выбор файла", "Choosing a file");
        self.jobs.start(title, None, move || match wait(picked) {
            Some(file) => {
                let name = file.path().file_stem().unwrap_or_default();
                let cue = Cue {
                    target,
                    slide,
                    name: name.to_string_lossy().into_owned(),
                };
                Report::Recording(cue, load(file.path(), limit, language))
            }
            None => Report::Picked(Vec::new()),
        });
    }

    pub(crate) fn place_recording(&mut self, cue: &Cue, result: Result<Recording, String>) {
        let recording = match result {
            Ok(recording) => recording,
            Err(reason) => return self.complain(&reason),
        };
        if !self.is_still_open(&cue.target) {
            return;
        }
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(cue.target.tab) else {
            return;
        };
        let document = &mut tab.document;
        let result =
            actions::insert_recording(document, cue.slide, &recording, &cue.name, language);
        if let Err(reason) = result {
            self.complain(&reason);
        }
        if self.window.active_id() == Some(cue.target.tab) {
            self.wants_focus = true;
        }
    }

    /// Открывает запись слайда программой, которую выбрал пользователь в
    /// системе. Внешнюю запись программа не загружает.
    pub(crate) fn play_recording(
        &mut self,
        ctx: &egui::Context,
        tab: TabId,
        slide: SlideId,
        shape: ShapeId,
    ) {
        let language = self.window.language;
        let Some(tab) = self.window.tab(tab) else {
            return;
        };
        let OpenDocument::Slides(opened) = &tab.document else {
            return;
        };
        let model = opened.session.model();
        let own = model.shape(slide, shape).ok();
        let Some(track) = own.and_then(|shape| shape.track.clone()) else {
            return;
        };
        if track.is_external {
            match ro_host::is_safe(&track.resource) {
                true => self.ask(ctx, Question::Link(track.resource)),
                false => self.complain(&tr!(
                    language,
                    "запись лежит вне презентации: {}",
                    "the recording is stored outside the presentation: {}",
                    track.resource
                )),
            }
            return;
        }
        let recording = match stored(model, &|name| opened.file.resource(name), &track) {
            Ok(recording) => recording,
            Err(error) => return self.complain(&error.localize(language)),
        };
        let path = self.shared.extracted.put(&recording);
        if path.and_then(|path| ro_host::open_media(&path)).is_err() {
            self.complain(language.pick(
                "не удалось открыть запись в проигрывателе",
                "could not open the recording in a player",
            ));
        }
    }
}

/// Запись из презентации. Её вид и расширение определяет содержимое: программа
/// под видом записи не запустится.
pub(crate) fn stored<'a>(
    model: &'a Presentation,
    file: &dyn Fn(&str) -> Option<&'a [u8]>,
    track: &Track,
) -> Result<Recording, DocumentError> {
    let known = model.resource(&track.resource);
    let bytes = known.or_else(|| file(&track.resource));
    read_recording(bytes.map(<[u8]>::to_vec).unwrap_or_default())
}

/// Читает файл в фоне: видео занимает сотни мегабайт.
fn load(path: &Path, limit: u64, language: Language) -> Result<Recording, String> {
    let bytes = ro_storage::read(path, limit);
    let bytes = bytes.map_err(|error| error.localize(language))?;
    read_recording(bytes).map_err(|error| error.localize(language))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_is_kept_private_and_removed() {
        let mut extracted = Extracted::default();
        let recording = read_recording(b"RIFF\0\0\0\0WAVEfmt ".to_vec()).unwrap();
        let first = extracted.put(&recording).unwrap();
        let second = extracted.put(&recording).unwrap();
        assert_ne!(first, second);
        assert_eq!(first.extension().unwrap(), "wav");
        let folder = first.parent().unwrap().to_owned();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        drop(extracted);
        assert!(!folder.exists());
    }
}
