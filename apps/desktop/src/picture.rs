//! Вставка изображения из файла в документ, на лист, на страницу PDF или слайд.

use std::path::Path;

use rfd::AsyncFileDialog;
use ro_documents::read_picture;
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
}

impl App {
    /// `replaces` — вместо выбранного изображения.
    pub(crate) fn pick_image(&mut self, replaces: Option<ro_writer::shapes::PictureFit>) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let place = match replaces {
            Some(fit) => actions::replacement_place(&tab.document, fit),
            None => actions::picture_place(&tab.document),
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
        let picture = match result {
            Ok(picture) => picture,
            Err(reason) => return self.complain(&reason),
        };
        if matches!(
            spot.place,
            PicturePlace::SlidePicture(..)
                | PicturePlace::TextPicture(..)
                | PicturePlace::Page(..)
                | PicturePlace::Content(..)
                | PicturePlace::Mark(..)
        ) && self.window.resolve(&spot.target).is_err()
        {
            return self.complain(self.window.language.pick(
                "Документ изменился. Выберите рисунок заново.",
                "The document changed. Select the picture again.",
            ));
        }
        if !self.is_still_open(&spot.target) {
            return;
        }
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(spot.target.tab) else {
            return;
        };
        let document = &mut tab.document;
        if let Err(reason) =
            actions::insert_picture(document, spot.place, picture, &spot.name, language)
        {
            self.complain(&reason);
        }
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
