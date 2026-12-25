//! Фоновое чтение одного объекта или видимой части страницы.
//! Снимок сохраняет выбор даже при смене вкладки.

use image::RgbaImage;
use rfd::AsyncFileDialog;
use ro_documents::OpenDocument;
use ro_i18n::{Localize, Phrase};
use ro_render_pdf::Renderer;
use ro_shell::actions::{self, PicturePlace};
use std::sync::Arc;

use super::{Output, Printed, Ready, Task, transform};
use crate::app::App;
use crate::jobs::{Report, wait};

impl App {
    pub(crate) fn pdf_image(&mut self, task: Task) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        let language = self.window.language;
        if !matches!(task, Task::Copy | Task::CopyAsShown | Task::Export)
            && tab.document.read_only().is_some()
        {
            return;
        }
        let session = &opened.session;
        let selection = *session.selection();
        let Some(page) = session.model().pages.get(selection.page) else {
            return;
        };
        let (place, rect) = match actions::pdf_picture(session) {
            Some(picture) => picture,
            None => {
                let Some(region) = selection
                    .region
                    .filter(|_| matches!(task, Task::Copy | Task::Export))
                else {
                    return;
                };
                (PicturePlace::Page(selection.page, Some(region)), region)
            }
        };
        // Не копируем исходный материал под ещё не применённой редакцией.
        if page.may_hide_data(&rect) {
            return self.complain(language.pick(
                "Выделение пересекает область удаления данных или неизвестную пометку.",
                "The selection overlaps a redaction or an unknown annotation.",
            ));
        }
        let target = tab.target();
        let file = Arc::clone(&opened.file);
        let bounds = page.bounds();
        let page = page.clone();
        let model = matches!(place, PicturePlace::Page(..)).then(|| session.model().clone());
        let read = move || {
            let failed = || {
                language
                    .pick(
                        "Не удалось прочитать изображение.",
                        "Could not read the image.",
                    )
                    .to_owned()
            };
            let raw = match place {
                PicturePlace::Content(_, n) => match task {
                    Task::Copy => file.extract_image_for_clipboard(&page, n),
                    Task::Cut => file.extract_image_for_cut(&page, n),
                    Task::Rotate { .. } | Task::Adjust { .. } | Task::Crop(_) => {
                        file.extract_image_for_edit(&page, n)
                    }
                    _ => file.extract_image(&page, n),
                },
                PicturePlace::Mark(_, id) => {
                    let mark = page
                        .annotations
                        .iter()
                        .find(|mark| mark.id == id)
                        .ok_or_else(failed)?;
                    file.extract_stamp(&page, mark)
                }
                PicturePlace::Page(index, _) => {
                    // Снимок текущей редакции учитывает поворот, вставленные и пустые страницы.
                    let model = model.ok_or_else(failed)?;
                    let (bytes, index) = if file.is_locked() {
                        let ro_pdf::PageSource::File(n) = page.source else {
                            return Err(failed());
                        };
                        (Arc::clone(file.bytes()), n)
                    } else {
                        (
                            file.write(&model).map_err(|e| e.localize(language))?.into(),
                            index,
                        )
                    };
                    let image = Renderer::open(bytes)
                        .and_then(|r| r.region(index, rect, 3.0))
                        .map_err(|e| e.localize(language))?;
                    return RgbaImage::from_raw(
                        image.width as u32,
                        image.height as u32,
                        image.pixels,
                    )
                    .ok_or_else(failed);
                }
                _ => return Err(failed()),
            }
            .map_err(|e| e.localize(language))?;
            let (width, height) = raw.size();
            RgbaImage::from_raw(width, height, raw.rgba().to_vec()).ok_or_else(failed)
        };
        let title = Phrase::new("Изображение PDF", "PDF image");
        if task == Task::Export {
            let origin = tab.source.as_ref().map(|s| s.path.clone());
            let dialog = AsyncFileDialog::new()
                .set_title(language.pick("Сохранить изображение", "Save image"))
                .add_filter("PNG", &["png"])
                .set_file_name(language.pick("Изображение.png", "Image.png"))
                .save_file();
            self.jobs.start(title, None, move || {
                let Some(picked) = wait(dialog) else {
                    return Report::Picked(Vec::new());
                };
                let path = crate::export::named(picked.path(), ro_export::Format::Png);
                Report::Exported(read().and_then(|image| {
                    let png = transform::png(&image, language)?;
                    ro_shell::store_export(
                        picked.path(),
                        &path,
                        &png,
                        origin.as_deref(),
                        language,
                    )?;
                    Ok(crate::export::summary(&[path], false, language))
                }))
            });
            return;
        }
        let token = Arc::new(());
        if matches!(task, Task::Copy | Task::CopyAsShown | Task::Cut) {
            self.shared.board.clip = None;
            self.shared.board.waiting = None;
            self.shared.board.requested = None;
            self.shared.board.pending = Some(Arc::downgrade(&token));
        }
        self.jobs.start(title, None, move || {
            let output = match task {
                Task::Copy | Task::CopyAsShown | Task::Cut => Output::Clipboard(
                    token,
                    task == Task::Cut,
                    read().map(|image| {
                        let printed = Printed::new(&image, rect);
                        (image, printed)
                    }),
                ),
                _ => Output::Change(
                    read().and_then(|raw| transform::apply(raw, rect, bounds, task, language)),
                ),
            };
            Report::PdfImage(Box::new(Ready {
                target,
                place,
                output,
            }))
        });
    }
}
