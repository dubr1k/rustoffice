//! Распознавание всех сканов документа PDF.

use std::sync::Arc;

use egui::Context;
use ro_documents::OpenDocument;
use ro_i18n::{Localize, Phrase, tr};
use ro_ocr::Reader;
use ro_pdf::{OcrLayer, PagePlace};
use ro_shell::Target;
use ro_tasks::Cancel;

use crate::app::App;
use crate::dialogs::sentence;
use crate::jobs::Report;

/// Прочитанные сканы. Готовое не пропадает, если работу остановили или
/// очередная страница не читается.
pub struct Scanned {
    layers: Vec<(PagePlace, OcrLayer)>,
    /// Сколько областей собирались прочитать.
    total: usize,
    error: Option<String>,
}

impl App {
    pub(crate) fn recognize_pages(&mut self, selected_only: bool) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        let (target, language) = (tab.target(), self.window.language);
        let model = opened.session.model();
        if tab.document.read_only().is_some() {
            return;
        }
        let selected = opened.session.selection().pages();
        let scans = model
            .scans()
            .into_iter()
            .filter(|(index, _)| !selected_only || selected.contains(index));
        let scans = scans.map(|(page, region)| (model.pages[page].place(), region));
        let scans: Vec<_> = scans.collect();
        if scans.is_empty() {
            return self.complain(&ro_pdf::EditError::NoScans.localize(language));
        }
        let bytes = Arc::clone(opened.file.bytes());
        let languages = self.shared.settings.ocr.clone();
        let cancel = Cancel::new();
        let title = Phrase::new("Распознавание документа", "Recognizing the document");
        self.jobs.start(title, Some(cancel.clone()), move || {
            let mut scanned = Scanned {
                layers: Vec::new(),
                total: scans.len(),
                error: None,
            };
            let work = || {
                let mut reader = Reader::open(bytes)?;
                for (place, region) in scans {
                    let layer = reader.read(&place, region, &languages, &cancel)?;
                    scanned.layers.push((place, layer));
                }
                Ok(())
            };
            let result: Result<(), ro_ocr::OcrError> = work();
            // Остановка по просьбе пользователя — не ошибка.
            let error = result.err().filter(|_| !cancel.is_cancelled());
            scanned.error = error.map(|error| error.localize(language));
            Report::Scanned(target, Box::new(scanned))
        });
    }

    /// Добавляет слои одним шагом отмены. Сомнительные слова подчёркнуты на
    /// страницах, исправляют их на панели свойств.
    pub(crate) fn scanned(&mut self, ctx: &Context, target: &Target, scanned: Scanned) {
        let language = self.window.language;
        let Scanned {
            layers,
            total,
            error,
        } = scanned;
        let count = layers.len();
        if let (0, Some(reason)) = (count, &error) {
            return self.complain(reason);
        }
        if count == 0 || !self.is_still_open(target) {
            return;
        }
        let Some(tab) = self.window.tab_mut(target.tab) else {
            return;
        };
        let OpenDocument::Pdf(opened) = &mut tab.document else {
            return;
        };
        let model = opened.session.model();
        // За время работы страницы могли переставить, удалить или распознать.
        let found = layers.iter();
        let found = found.filter_map(|(place, layer)| model.find_layer(place, layer));
        let found = found.filter(|(page, layer)| {
            !layer.words.is_empty() && model.ocr_region(*page, layer.region).is_ok()
        });
        let found: Vec<(usize, OcrLayer)> = found.collect();
        if found.is_empty() {
            return self.complain(language.pick(
                "на сканах не нашлось текста",
                "no text was found on the scans",
            ));
        }
        let words = found.iter().flat_map(|(_, layer)| &layer.words);
        let doubtful = words.filter(|word| word.is_doubtful()).count();
        let edit = model.accept_scans(found);
        let result = edit.and_then(|edit| opened.session.commit(edit));
        if let Err(error) = result {
            return self.complain(&error.localize(language));
        }
        if let Some(reason) = error {
            let reason = sentence(&reason);
            return self.complain(&tr!(
                language,
                "распознано сканов: {count} из {total}. {reason}",
                "scans recognized: {count} of {total}. {reason}"
            ));
        }
        let text = match doubtful {
            0 => tr!(
                language,
                "Распознано сканов: {count} из {total}.",
                "Scans recognized: {count} of {total}."
            ),
            _ => tr!(
                language,
                "Распознано сканов: {count} из {total}. Сомнительных слов: {doubtful}, они подчёркнуты.",
                "Scans recognized: {count} of {total}. Doubtful words: {doubtful}, they are underlined."
            ),
        };
        self.say(ctx, text);
    }
}
