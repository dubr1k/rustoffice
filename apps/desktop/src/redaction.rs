//! Копия PDF без содержимого, отмеченного к удалению.

use std::path::Path;

use egui::Context;
use rfd::AsyncFileDialog;
use ro_documents::OpenDocument;
use ro_i18n::{Phrase, tr};
use ro_shell::{PageExport, TabId};

use crate::app::App;
use crate::dialogs::{Question, sentence};
use crate::jobs::{Report, wait};

impl App {
    /// Называет последствия до выбора файла.
    pub(crate) fn ask_redact(&mut self, ctx: &Context) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        let places = ro_commands::echoes(opened.session.model(), self.window.language);
        let question = Question::Redact(tab.id(), places);
        self.ask(ctx, question);
    }

    /// Записывает копию в фоне и открывает её рядом. Сам документ остаётся
    /// прежним вместе с отметками.
    pub(crate) fn redact(&mut self, id: TabId, white: bool) {
        let language = self.window.language;
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let stem = Path::new(&tab.name).file_stem().unwrap_or_default();
        let stem = stem.to_string_lossy();
        let name = tr!(
            language,
            "{stem} без отмеченного.pdf",
            "{stem} redacted.pdf"
        );
        let mut dialog = AsyncFileDialog::new()
            .set_title(language.pick("Сохранить копию", "Save a copy"))
            .set_file_name(name)
            .add_filter("PDF", &["pdf"]);
        let folder = tab.source.as_ref().and_then(|source| source.path.parent());
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let export = PageExport::new(tab);
        let picked = dialog.save_file();
        let title = Phrase::new("Удаление отмеченного", "Removing marked content");
        self.jobs.start(title, None, move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let path = crate::export::named(file.path(), ro_export::Format::Pdf);
            match export.write_redacted_to(file.path(), &path, language, white) {
                Ok(()) => Report::Picked(vec![path]),
                Err(reason) => {
                    let reason = sentence(&reason);
                    Report::Exported(Err(tr!(
                        language,
                        "Копия не записана. {reason}",
                        "The copy was not written. {reason}"
                    )))
                }
            }
        });
    }
}
