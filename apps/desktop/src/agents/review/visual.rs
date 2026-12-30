//! Одна пара снимков на предложение. Рендер не блокирует окно и не переживает отзыв.

use std::sync::{Arc, mpsc};

use egui::{ColorImage, Image, TextureHandle, TextureOptions, Ui};
use ro_agent_access::{SlideReview, SlideReviews};
use ro_i18n::{Language, tr};
use ro_tasks::Cancel;

#[derive(Default)]
pub(in crate::agents) struct Preview {
    index: usize,
    pending: Option<Pending>,
    images: Option<Result<Images, ()>>,
}

struct Pending {
    cancel: Cancel,
    recv: mpsc::Receiver<Option<SlideReview>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct Images {
    before: Option<(usize, TextureHandle)>,
    after: Option<(usize, TextureHandle)>,
}

impl Images {
    fn load(ui: &Ui, slide: SlideReview) -> Result<Self, ()> {
        let load = |name, page: Option<usize>, png: Option<Vec<u8>>| {
            page.zip(png)
                .map(|(page, bytes)| texture(ui, name, &bytes).map(|image| (page, image)))
                .transpose()
        };
        Ok(Self {
            before: load("Agent slide before", slide.before_page, slide.before)?,
            after: load("Agent slide proposed", slide.after_page, slide.after)?,
        })
    }
}

impl Preview {
    pub(super) fn show(&mut self, ui: &mut Ui, language: Language, slides: &Arc<SlideReviews>) {
        ui.separator();
        let count = slides.count();
        if count > 1 {
            let previous = self.index;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.index > 0,
                        egui::Button::new(language.pick("Назад", "Back")),
                    )
                    .on_hover_text(language.pick("Предыдущий слайд", "Previous slide"))
                    .clicked()
                {
                    self.index -= 1;
                }
                let number = self.index + 1;
                ui.strong(tr!(language, "{number} из {count}", "{number} of {count}"));
                if ui
                    .add_enabled(
                        number < count,
                        egui::Button::new(language.pick("Вперёд", "Next")),
                    )
                    .on_hover_text(language.pick("Следующий слайд", "Next slide"))
                    .clicked()
                {
                    self.index += 1;
                }
            });
            if previous != self.index {
                self.images = None;
                self.pending = None;
            }
        }
        if self.images.is_none() && self.pending.is_none() {
            let (send, recv) = mpsc::channel();
            let slides = Arc::clone(slides);
            let index = self.index;
            let cancel = Cancel::new();
            self.pending = Some(Pending {
                cancel: cancel.clone(),
                recv,
            });
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = slides.render(index, &cancel).ok();
                if send.send(result).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        if let Some(pending) = &self.pending {
            self.images = Some(match pending.recv.try_recv() {
                Ok(Some(slide)) => Images::load(ui, slide),
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => Err(()),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(language.pick("Готовим сравнение…", "Preparing comparison…"));
                    });
                    return;
                }
            });
            self.pending = None;
        }
        let Some(Ok(images)) = &self.images else {
            return unavailable(ui, language);
        };
        draw_pair(ui, language, images);
    }
}

fn draw_pair(ui: &mut Ui, language: Language, images: &Images) {
    ui.weak(language.pick(
        "Внешний вид может отличаться при открытии в других программах.",
        "Appearance may differ in other applications.",
    ));
    let draw = |ui: &mut Ui, before_side: bool| {
        let (heading, image) = if before_side {
            (language.pick("Было", "Before"), &images.before)
        } else {
            (language.pick("Станет", "Proposed"), &images.after)
        };
        if let Some((page, texture)) = image {
            let title = tr!(
                language,
                "{heading} — слайд {page}",
                "{heading} — slide {page}"
            );
            ui.label(&title);
            let resolution = texture.resolution_vec2();
            let width = ui.available_width().clamp(1.0, 480.0);
            let size = resolution * (width / resolution.x);
            ui.add(Image::new((texture.id(), size)).alt_text(title));
        } else {
            ui.label(heading);
            ui.weak(language.pick("Слайда нет", "No slide"));
        }
    };
    if ui.available_width() >= 480.0 {
        ui.columns(2, |columns| {
            draw(&mut columns[0], true);
            draw(&mut columns[1], false);
        });
    } else {
        draw(ui, true);
        draw(ui, false);
    }
}

fn texture(ui: &Ui, name: &str, bytes: &[u8]) -> Result<TextureHandle, ()> {
    let png = eframe::icon_data::from_png_bytes(bytes).map_err(|_| ())?;
    let max = ui.ctx().input(|input| input.max_texture_side);
    if png.width == 0 || png.height == 0 || png.width as usize > max || png.height as usize > max {
        return Err(());
    }
    let pixels =
        ColorImage::from_rgba_unmultiplied([png.width as usize, png.height as usize], &png.rgba);
    Ok(ui.ctx().load_texture(name, pixels, TextureOptions::LINEAR))
}

pub(super) fn unavailable(ui: &mut Ui, language: Language) {
    ui.separator();
    ui.weak(language.pick(
        "Не удалось показать слайд. Проверьте текст изменений ниже.",
        "The slide preview is unavailable. Review the text changes below.",
    ));
}
