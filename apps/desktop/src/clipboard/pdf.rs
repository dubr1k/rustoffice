//! В буфер уходит один объект. Только по просьбе скопировать область
//! отрисовываем вместе с ним фон страницы и соседние пометки.

mod placement;
mod source;
mod transform;

pub(super) use placement::Printed;
pub(crate) use placement::paste_at;

use std::sync::Arc;

use egui::{ColorImage, Context};
use image::RgbaImage;
use ro_documents::OpenDocument;
use ro_pdf::{Picture, Rect};
use ro_shell::actions::{self, PicturePlace};
use ro_shell::{Action, TabId, Target};

use crate::app::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Task {
    Copy,
    CopyAsShown,
    Cut,
    Export,
    Rotate {
        clockwise: bool,
    },
    /// Угол по часовой стрелке в десятых долях градуса и доля текущей непрозрачности.
    Adjust {
        tenths: i16,
        opacity: u8,
    },
    /// Поля в процентах слева, сверху, справа и снизу.
    Crop([u8; 4]),
}

enum Output {
    Clipboard(Arc<()>, bool, Result<(RgbaImage, Printed), String>),
    Change(Result<(Picture, Rect), String>),
}

pub(crate) struct Ready {
    target: Target,
    place: PicturePlace,
    output: Output,
}

impl Ready {
    pub(crate) fn changes(&self, active: Option<TabId>) -> bool {
        active == Some(self.target.tab) && !matches!(self.output, Output::Clipboard(_, false, _))
    }
}

impl App {
    pub(super) fn copy_in_progress(&mut self) -> bool {
        if self
            .shared
            .board
            .pending
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .is_none()
        {
            return false;
        }
        if let Some(tab) = self.window.active()
            && matches!(tab.document, OpenDocument::Pdf(_))
        {
            self.shared.board.waiting = Some(tab.target());
            return true;
        }
        let text = self.window.language.pick(
            "Изображение ещё копируется. Повторите вставку через мгновение.",
            "An image is still being copied. Paste again in a moment.",
        );
        self.say(&self.jobs.context().clone(), text.to_owned());
        true
    }

    pub(crate) fn pdf_image_ready(&mut self, ctx: &Context, ready: Ready) {
        let Ready {
            target,
            place,
            output,
        } = ready;
        let language = self.window.language;
        let changed = language.pick(
            "Документ или выделение изменились. Выберите изображение заново.",
            "The document or selection changed. Select the image again.",
        );
        match output {
            Output::Clipboard(token, cut, result) => {
                let board = &mut self.shared.board;
                if !board
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.ptr_eq(&Arc::downgrade(&token)))
                {
                    return;
                }
                board.pending = None;
                let waiting = board.waiting.take();
                let (image, printed) = match result {
                    Ok(image) => image,
                    Err(error) => return self.complain(&error),
                };
                if cut
                    && !self.window.resolve(&target).is_ok_and(|tab| {
                        actions::replaced_picture(&tab.document) == Some(place)
                            && actions::is_available(&tab.document, &Action::Delete)
                    })
                {
                    return self.complain(changed);
                }
                let (width, height) = (image.width() as usize, image.height() as usize);
                let stored = board.system().is_some_and(|system| {
                    system
                        .set_image(arboard::ImageData {
                            width,
                            height,
                            bytes: image.as_raw().as_slice().into(),
                        })
                        .is_ok()
                });
                if !stored {
                    // Команда egui не подтверждает запись. Вырезать без подтверждения нельзя.
                    if cut {
                        return self.complain(language.pick(
                            "Буфер обмена недоступен. Изображение осталось на месте.",
                            "Clipboard unavailable. The image was left in place.",
                        ));
                    }
                    ctx.copy_image(ColorImage::from_rgba_unmultiplied(
                        [width, height],
                        image.as_raw(),
                    ));
                }
                board.printed = Some(printed);
                let paste =
                    waiting.is_some() && self.window.active().map(|tab| tab.target()) == waiting;
                if cut {
                    let Ok(tab) = self.window.resolve(&target) else {
                        return self.complain(changed);
                    };
                    if let Err(reason) = actions::run(&mut tab.document, &Action::Delete, language)
                    {
                        return self.complain(&reason);
                    }
                } else {
                    self.say(
                        ctx,
                        language
                            .pick("Изображение скопировано.", "Image copied.")
                            .to_owned(),
                    );
                }
                if paste {
                    self.request_paste(ctx, false);
                }
            }
            Output::Change(result) => {
                let (picture, rect) = match result {
                    Ok(value) => value,
                    Err(error) => return self.complain(&error),
                };
                let Ok(tab) = self.window.resolve(&target) else {
                    return self.complain(changed);
                };
                if actions::replaced_picture(&tab.document) != Some(place) {
                    return self.complain(changed);
                }
                // После поворота рамка может захватить соседнюю область удаления.
                let OpenDocument::Pdf(opened) = &tab.document else {
                    return self.complain(changed);
                };
                let page = opened.session.selection().page;
                if opened
                    .session
                    .model()
                    .pages
                    .get(page)
                    .is_some_and(|p| p.may_hide_data(&rect))
                {
                    return self.complain(language.pick(
                        "Новая рамка пересекает область удаления данных или неизвестную пометку.",
                        "The new frame overlaps a redaction or an unknown annotation.",
                    ));
                }
                if let Err(reason) = actions::change_pdf_picture(
                    &mut tab.document,
                    place,
                    picture,
                    Some(rect),
                    language,
                ) {
                    self.complain(&reason);
                }
            }
        }
    }
}
