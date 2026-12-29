//! Системный буфер обмена: текст вместе с HTML, вставка с оформлением, без
//! него и вставка изображения.

pub(crate) mod pdf;

use std::sync::Arc;

use arboard::Clipboard;
use egui::{ColorImage, Context, ViewportCommand};
use ro_documents::{OpenDocument, read_picture};
use ro_excerpt::Excerpt;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_shell::actions::{self, Action, Clip};

use crate::app::App;
use crate::jobs::Report;
use crate::keys::{self, take_clipboard};
use crate::picture::Spot;
use crate::views::View;

/// Доступ к HTML. egui работает только с текстом и изображениями.
#[derive(Default)]
pub(crate) struct Board {
    /// В X11 содержимое раздаёт сама программа, пока объект жив.
    system: Option<Clipboard>,
    is_unavailable: bool,
    /// Скопированное программой.
    pub clip: Option<Clip>,
    /// Следующая вставка — только текст.
    is_plain: bool,
    /// Очередной запрос отменяет выдачу предыдущего рисунка.
    pending: Option<std::sync::Weak<()>>,
    /// В системном буфере теряется печатный размер объекта PDF.
    printed: Option<pdf::Printed>,
    /// Вставка сразу после копирования большого рисунка ждёт того же запроса.
    waiting: Option<ro_shell::Target>,
    /// Между вызовом из меню и ответом системы вкладка может смениться.
    requested: Option<ro_shell::Target>,
}

impl Board {
    /// Остаётся обмен текстом и изображениями через egui.
    pub fn without_system() -> Self {
        Self {
            is_unavailable: true,
            ..Self::default()
        }
    }

    /// Буфер открывается при первом обращении: без него запуск быстрее.
    fn system(&mut self) -> Option<&mut Clipboard> {
        if self.system.is_none() && !self.is_unavailable {
            self.system = Clipboard::new().ok();
            self.is_unavailable = self.system.is_none();
        }
        self.system.as_mut()
    }

    /// Кладёт в буфер текст, а если есть оформление, то и HTML.
    pub fn put(&mut self, ctx: &Context, clip: Clip) {
        self.pending = None;
        self.printed = None;
        let html = clip.excerpt().map(ro_html::write);
        let is_put = html.is_some_and(|html| {
            let system = self.system();
            system.is_some_and(|system| system.set_html(html.as_str(), Some(clip.text())).is_ok())
        });
        if !is_put {
            ctx.copy_text(clip.text().to_owned());
        }
        self.clip = Some(clip);
    }

    /// Содержимое с оформлением из другой программы.
    fn excerpt(&mut self) -> Option<Excerpt> {
        let html = self.system()?.get().html().ok()?;
        if html.len() > ro_html::MAX_BYTES {
            return None;
        }
        let excerpt = ro_html::read(&html);
        (!excerpt.is_empty() && excerpt.is_rich()).then_some(excerpt)
    }
}

impl App {
    pub(crate) fn copy(&mut self, ctx: &Context) -> bool {
        self.shared.board.pending = None;
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return false;
        };
        if let OpenDocument::Pdf(opened) = &tab.document {
            let session = &opened.session;
            if actions::pdf_picture(session).is_some()
                || (session.selection().region.is_some()
                    && actions::copy(&tab.document, language).is_none())
            {
                self.pdf_image(pdf::Task::Copy);
                return true;
            }
        }
        let shown = match self.views.get(&tab.id()) {
            Some(View::Writer(view)) => view.preview_text(),
            _ => None,
        };
        if let Some(text) = shown {
            self.shared.board.clip = None;
            let is_copied = !text.is_empty();
            if is_copied {
                ctx.copy_text(text);
            }
            return is_copied;
        }
        let group = match (self.views.get(&tab.id()), &tab.document) {
            (Some(View::Slides(view)), OpenDocument::Slides(opened)) => {
                view.picked_slides(&opened.session)
            }
            _ => None,
        };
        let clip = actions::copy_selection(&tab.document, group, language);
        match clip {
            Some(clip) => self.shared.board.put(ctx, clip),
            None => {
                self.shared.board.clip = None;
                return false;
            }
        }
        true
    }

    pub(crate) fn cut(&mut self, ctx: &Context) {
        if let Some(tab) = self.window.active()
            && matches!(tab.document, OpenDocument::Pdf(_))
        {
            // Не удалять страницу или пометку из-за события Cut в обход меню.
            if actions::replaced_picture(&tab.document).is_some()
                && self.window.can_run(&Action::Delete)
            {
                self.pdf_image(pdf::Task::Cut);
            }
            return;
        }
        if let Some(tab) = self.window.active()
            && let OpenDocument::Slides(opened) = &tab.document
            && opened.session.selection().text.is_none()
            && opened.session.selection().shape.is_none()
        {
            let remove = Action::from(actions::SlideAction::Remove);
            if !self.window.can_run(&remove)
                || !self.copy(ctx)
                || !self.shared.board.clip.as_ref().is_some_and(Clip::is_slides)
            {
                return;
            }
            if let Some(tab) = self.window.active_mut()
                && let Some(View::Slides(view)) = self.views.get_mut(&tab.id())
                && let OpenDocument::Slides(opened) = &mut tab.document
                && view.picked_slides(&opened.session).is_some()
            {
                if let Err(error) = view.remove_picked(&mut opened.session) {
                    self.complain(&error.localize(self.window.language));
                }
                self.wants_focus = true;
            } else {
                self.edit(&remove);
            }
            return;
        }
        // Без скопированного текста удаление было бы потерей.
        if self.window.can_run(&Action::Delete) && self.copy(ctx) {
            self.shared.board.clip = self.shared.board.clip.take().map(Clip::cut);
            self.edit(&Action::Delete);
        }
    }

    /// Просит у системы содержимое буфера. Оно придёт событием следующего
    /// кадра.
    pub(crate) fn request_paste(&mut self, ctx: &Context, is_plain: bool) {
        if self.copy_in_progress() {
            return;
        }
        self.wants_focus = true;
        self.shared.board.requested = self
            .window
            .active()
            .filter(|tab| matches!(tab.document, OpenDocument::Pdf(_)))
            .map(|tab| tab.target());
        self.shared.board.is_plain = is_plain;
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }

    /// События буфера обмена, которые не забрало поле ввода.
    pub(crate) fn clipboard(&mut self, ctx: &Context) {
        for event in take_clipboard(ctx) {
            if matches!(event, keys::Clipboard::Paste(_) | keys::Clipboard::Image(_))
                && let Some(target) = self.shared.board.requested.take()
                && self.window.active().map(|tab| tab.target()) != Some(target)
            {
                self.shared.board.is_plain = false;
                self.complain(self.window.language.pick(
                    "Документ изменился. Повторите вставку.",
                    "The document changed. Paste again.",
                ));
                continue;
            }
            match event {
                keys::Clipboard::Copy => drop(self.copy(ctx)),
                keys::Clipboard::Cut => self.cut(ctx),
                keys::Clipboard::Paste(text) => self.paste(ctx, &text),
                keys::Clipboard::Image(image) => self.paste_image(image),
            }
        }
    }

    fn paste(&mut self, ctx: &Context, text: &str) {
        if self.copy_in_progress() {
            return;
        }
        let is_plain = std::mem::take(&mut self.shared.board.is_plain);
        self.show_markup_for(&Action::Delete);
        let language = self.window.language;
        if let Some(tab) = self.window.active_mut()
            && let OpenDocument::Pdf(opened) = &tab.document
        {
            let current = self.views.get(&tab.id()).and_then(View::pdf);
            let page = current.map(|view| view.paste_page(opened.session.selection()));
            if let Err(reason) = actions::paste_pdf_text(
                &mut tab.document,
                page,
                text,
                language,
                &self.shared.settings.author,
            ) {
                self.complain(&reason);
            }
            return;
        }
        let is_own = self
            .shared
            .board
            .clip
            .as_ref()
            .is_some_and(|clip| clip.is_same(text));
        let excerpt = match is_plain || is_own {
            true => None,
            false => self.shared.board.excerpt(),
        };
        let clip = self
            .shared
            .board
            .clip
            .as_ref()
            .filter(|_| is_own && !is_plain);
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        let document = &mut tab.document;
        let result = match (clip, &excerpt) {
            (Some(clip), _) => actions::paste_clip(document, clip, language),
            (None, Some(excerpt)) => actions::paste_excerpt(document, excerpt, language),
            (None, None) => actions::paste(document, text, language).map(|()| 0),
        };
        match result {
            Ok(0) => {}
            Ok(count) => {
                let text = tr!(
                    language,
                    "Текст вставлен, изображений пропущено: {count}.",
                    "Text pasted, images skipped: {count}."
                );
                self.say(ctx, text);
            }
            Err(reason) => self.complain(&reason),
        }
    }

    /// Изображение из буфера становится рисунком PNG.
    fn paste_image(&mut self, image: Arc<ColorImage>) {
        self.shared.board.is_plain = false;
        if self.copy_in_progress() {
            return;
        }
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let Some(mut place) = actions::picture_place(&tab.document) else {
            let text = language.pick(
                "сюда нельзя вставить изображение",
                "an image cannot be pasted here",
            );
            return self.complain(text);
        };
        let mut printed = None;
        if let OpenDocument::Pdf(opened) = &tab.document {
            let current = self
                .views
                .get(&tab.id())
                .and_then(View::pdf)
                .map(|view| view.paste_page(opened.session.selection()));
            place = pdf::paste_at(&opened.session, current);
            if let actions::PicturePlace::Page(index, None) = place {
                printed = self.shared.board.printed.zip(
                    opened
                        .session
                        .model()
                        .pages
                        .get(index)
                        .map(ro_pdf::Page::bounds),
                );
            }
        }
        let mut spot = Spot {
            following: Default::default(),
            target: tab.target(),
            place,
            name: language.pick("Изображение", "Image").to_owned(),
        };
        let title = Phrase::new("Вставка изображения", "Pasting an image");
        self.jobs.start(title, None, move || {
            if let Some((source, bounds)) = printed
                && let actions::PicturePlace::Page(_, area) = &mut spot.place
            {
                *area = source.area(&image, bounds);
            }
            let picture = encode(&image, language);
            Report::Image(spot, picture)
        });
    }
}

fn encode(image: &ColorImage, language: Language) -> Result<ro_pdf::Picture, String> {
    let broken = || {
        let text = language.pick(
            "изображение из буфера обмена не читается",
            "the clipboard image cannot be read",
        );
        text.to_owned()
    };
    let [width, height] = image.resolution();
    let size = (u32::try_from(width), u32::try_from(height));
    let (Ok(width), Ok(height)) = size else {
        return Err(broken());
    };
    if width > 16384 || height > 16384 || width * height > 64 << 20 {
        return Err(broken());
    }
    let colors = image.pixels().iter();
    let pixels = colors.flat_map(|color| color.to_srgba_unmultiplied());
    let pixels = image::RgbaImage::from_raw(width, height, pixels.collect());
    let mut bytes = std::io::Cursor::new(Vec::new());
    let result = pixels.map(|pixels| pixels.write_to(&mut bytes, image::ImageFormat::Png));
    match result {
        Some(Ok(())) => read_picture(bytes.into_inner()).map_err(|error| error.localize(language)),
        _ => Err(broken()),
    }
}
