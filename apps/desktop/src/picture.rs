//! Вставка изображения из файла в документ, на лист, на страницу PDF или слайд.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use rfd::AsyncFileDialog;
use ro_documents::{OpenDocument, read_picture};
use ro_i18n::{Language, Localize, Phrase};
use ro_pdf::Picture;
use ro_shell::Target;
use ro_shell::actions::{self, PicturePlace};

use crate::app::App;
use crate::jobs::{Report, wait};

/// Место, выбранное до открытия системного окна.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub target: Target,
    pub place: PicturePlace,
    /// Имя выбранного файла.
    pub name: String,
    pub following: VecDeque<PathBuf>,
}

impl App {
    /// Перенос в окно отличается от «Открыть». Изображения идут в исходную
    /// вкладку по одному, чтобы не распаковывать несколько снимков одновременно.
    pub(crate) fn drop_files(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let (photos, documents): (Vec<_>, _) = files.into_iter().partition(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    ["png", "jpg", "jpeg"]
                        .iter()
                        .any(|e| ext.eq_ignore_ascii_case(e))
                })
        });
        self.enqueue(documents);
        if photos.is_empty() {
            return;
        }
        let Some(tab) = self
            .window
            .active()
            .filter(|tab| ro_shell::Command::InsertImage.is_available(Some(&tab.document)))
        else {
            return self.complain(self.window.language.pick(
                "Для вставки изображения откройте редактируемый документ Writer, Sheets, Slides или PDF.",
                "Open an editable Writer, Sheets, Slides or PDF document to insert an image.",
            ));
        };
        self.next_photo(tab.id(), photos.into());
    }

    fn image_place(&self, tab: &ro_shell::Tab) -> Option<PicturePlace> {
        if let OpenDocument::Pdf(opened) = &tab.document {
            let page = self
                .views
                .get(&tab.id())
                .and_then(crate::views::View::pdf)
                .map(|view| view.paste_page(opened.session.selection()));
            Some(crate::clipboard::pdf::paste_at(&opened.session, page))
        } else {
            actions::picture_place(&tab.document)
        }
    }

    fn next_photo(&mut self, id: ro_shell::TabId, mut files: VecDeque<PathBuf>) {
        let Some(path) = files.pop_front() else {
            return;
        };
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let Some(place) = self.image_place(tab) else {
            return;
        };
        let spot = Spot {
            target: tab.target(),
            place,
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            following: files,
        };
        let language = self.window.language;
        let limit = self.options().limits.max_file_bytes;
        self.jobs.start(
            Phrase::new("Вставка изображения", "Inserting an image"),
            None,
            move || Report::Image(spot, load(&path, limit, language)),
        );
    }

    /// `replaces` — вместо выбранного изображения.
    pub(crate) fn pick_image(&mut self, replaces: Option<ro_writer::shapes::PictureFit>) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let place = match replaces {
            Some(fit) => actions::replacement_place(&tab.document, fit),
            None => self.image_place(tab),
        };
        let Some(place) = place else {
            return;
        };
        let target = tab.target();
        let language = self.window.language;
        let limit = self.options().limits.max_file_bytes;
        let picked = AsyncFileDialog::new()
            .set_title(match replaces.is_some() {
                true => language.pick("Заменить изображение", "Replace the image"),
                false => language.pick("Вставить изображение", "Insert an image"),
            })
            .add_filter(
                language.pick("Изображения", "Images"),
                &["png", "jpg", "jpeg"],
            )
            .pick_file();
        let title = Phrase::new("Выбор файла", "Choosing a file");
        self.jobs.start(title, None, move || match wait(picked) {
            Some(file) => {
                let name = file.path().file_stem().unwrap_or_default();
                let spot = Spot {
                    following: VecDeque::new(),
                    target,
                    place,
                    name: name.to_string_lossy().into_owned(),
                };
                Report::Image(spot, load(file.path(), limit, language))
            }
            None => Report::Picked(Vec::new()),
        });
    }

    pub(crate) fn place_image(&mut self, spot: Spot, result: Result<Picture, String>) {
        if !self.is_still_open(&spot.target) {
            return;
        }
        if self.window.resolve(&spot.target).is_err() {
            return self.complain(self.window.language.pick(
                "Документ изменился. Выберите рисунок заново.",
                "The document changed. Select the picture again.",
            ));
        }
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(spot.target.tab) else {
            return;
        };
        let document = &mut tab.document;
        if let Err(reason) = result.and_then(|picture| {
            actions::insert_picture(
                document,
                spot.place,
                picture,
                &spot.name,
                &self.shared.settings.author,
                language,
            )
        }) {
            self.complain(&reason);
        }
        self.next_photo(spot.target.tab, spot.following);
        if self.window.active_id() == Some(spot.target.tab) {
            self.wants_focus = true;
        }
    }
}

/// Читает и распаковывает файл. Работает в фоне: снимок с камеры занимает
/// заметное время.
fn load(path: &Path, limit: u64, language: Language) -> Result<Picture, String> {
    let bytes = ro_storage::read(path, limit);
    let bytes = bytes.map_err(|error| error.localize(language))?;
    read_picture(bytes).map_err(|error| error.localize(language))
}
