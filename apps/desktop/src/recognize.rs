//! Распознавание выделенной области PDF.

use std::sync::Arc;

use egui::Context;
use ro_documents::OpenDocument;
use ro_i18n::{Localize, Phrase, tr};
use ro_ocr::Reader;
use ro_pdf::{OcrLayer, PagePlace};
use ro_pdf_view::Review;
use ro_shell::{Lost, Target};
use ro_tasks::Cancel;

use crate::app::App;
use crate::jobs::Report;
use crate::views::View;

impl App {
    pub(crate) fn recognize(&mut self) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        let selection = *opened.session.selection();
        let Some(region) = selection.region else {
            return;
        };
        // Страницу и область проверяем сразу: если под ней уже есть текст,
        // распознавание не запускается и причина видна без ожидания Tesseract.
        let checked = opened.session.model().ocr_region(selection.page, region);
        let target = tab.target();
        let page = opened.session.model().pages.get(selection.page);
        let (languages, language) = (self.shared.settings.ocr.clone(), self.window.language);
        if let Err(error) = checked {
            return self.complain(&error.localize(language));
        }
        let Some(place) = page.map(ro_pdf::Page::place) else {
            return;
        };
        let bytes = Arc::clone(opened.file.bytes());
        let cancel = Cancel::new();
        let title = Phrase::new("Распознавание текста", "Recognizing text");
        self.jobs.start(title, Some(cancel.clone()), move || {
            let read = Reader::open(bytes)
                .and_then(|mut reader| reader.read(&place, region, &languages, &cancel));
            let result = read.map_err(|error| error.localize(language));
            // Остановка по просьбе пользователя — не ошибка.
            match cancel.is_cancelled() {
                true => Report::Picked(Vec::new()),
                false => Report::Recognized(target, place, result),
            }
        });
    }

    /// Открыт ли тот же документ. За время ожидания его могли изменить.
    pub(crate) fn is_still_open(&mut self, target: &Target) -> bool {
        match self.window.resolve(target) {
            Ok(_) => true,
            Err(Lost::Outdated) => self
                .window
                .tab(target.tab)
                .is_some_and(|tab| tab.document.id() == target.document),
            Err(Lost::Closed) => false,
        }
    }

    /// Показывает распознанное для проверки. В документ оно пока не входит.
    /// Результат ждёт, если вкладка не на экране или в ней ещё проверяют прежний:
    /// новый стёр бы исправленные слова.
    pub(crate) fn recognized(
        &mut self,
        ctx: &Context,
        target: Target,
        page: PagePlace,
        result: Result<OcrLayer, String>,
    ) {
        let layer = match result {
            Ok(layer) => layer,
            Err(reason) => return self.complain(&reason),
        };
        if !self.is_still_open(&target) {
            return;
        }
        self.recognized.push_back((target, page, layer));
        if self.window.active_id() != Some(target.tab)
            && let Some(tab) = self.window.tab(target.tab)
        {
            let name = &tab.name;
            let text = tr!(
                self.window.language,
                "Текст распознан в «{name}».",
                "Text is recognized in “{name}”."
            );
            self.say(ctx, text);
        }
        self.next_review();
    }

    /// Показывает следующий результат в активной вкладке, если прежний уже
    /// приняли или отклонили.
    pub(crate) fn next_review(&mut self) {
        let Some(active) = self.window.active_id() else {
            return;
        };
        let mut waiting = self.recognized.iter();
        let Some(index) = waiting.position(|(target, ..)| target.tab == active) else {
            return;
        };
        let view = self.view(active).and_then(View::pdf_mut);
        if view.is_none_or(|view| view.review.is_some()) {
            return;
        }
        let Some((_, place, layer)) = self.recognized.remove(index) else {
            return;
        };
        // Страницу могли переставить, повернуть или удалить.
        let found = match self.window.tab(active).map(|tab| &tab.document) {
            Some(OpenDocument::Pdf(opened)) => opened.session.model().find_layer(&place, &layer),
            _ => None,
        };
        let Some((page, layer)) = found else {
            let language = self.window.language;
            self.complain(language.pick(
                "распознанной страницы в документе больше нет",
                "the recognized page is no longer in the document",
            ));
            return self.next_review();
        };
        if let Some(view) = self.view(active).and_then(View::pdf_mut) {
            view.review = Some(Review {
                page,
                layer,
                word: None,
            });
        }
        self.window.panels.focus = false;
        self.window.panels.inspector = true;
        self.window.panels.assistant = false;
    }
}
