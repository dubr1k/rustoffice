//! Сравнение и объединение открытого документа с файлом. Итог открывается
//! новой вкладкой, оба документа остаются прежними.

use rfd::AsyncFileDialog;
use ro_documents::{DocumentKind, Joining, OpenDocument, zoned_stamp};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_shell::load;

use crate::app::App;
use crate::jobs::{Report, wait};

/// Готовый документ, его имя и пояснения.
pub struct Joined {
    pub name: String,
    pub document: Box<OpenDocument>,
    pub notes: Vec<Phrase>,
}

fn title(kind: Joining) -> Phrase {
    match kind {
        Joining::Compare => Phrase::new("Сравнение документов", "Comparing documents"),
        Joining::Combine => Phrase::new("Объединение документов", "Combining documents"),
    }
}

impl App {
    /// Спрашивает второй документ: новую версию или экземпляр рецензента.
    pub(crate) fn join_file(&mut self, kind: Joining) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let (own, name) = (tab.document.clone(), tab.name.clone());
        let mut dialog = AsyncFileDialog::new()
            .set_title(match kind {
                Joining::Compare => language.pick("Новая версия", "New version"),
                Joining::Combine => {
                    language.pick("Экземпляр другого рецензента", "Copy of another reviewer")
                }
            })
            .add_filter(
                DocumentKind::Writer.name().get(language),
                DocumentKind::Writer.extensions(),
            );
        let folder = tab.source.as_ref().and_then(|source| source.path.parent());
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.pick_file();
        let options = self.options();
        let author = self.shared.settings.author.clone();
        self.jobs.start(title(kind), None, move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let created = zoned_stamp(ro_host::utc_offset_minutes());
            let other = load(file.path(), &options, language).map_err(String::from);
            let done = other.and_then(|other| {
                let done = own.joined(&other.document, kind, &author, created);
                done.map_err(|error| error.localize(language))
            });
            Report::Joined(done.map(|(document, losses)| Joined {
                name: joined_name(&name, kind, language),
                document: Box::new(document),
                notes: losses.notes(),
            }))
        });
    }

    pub(crate) fn joined(&mut self, result: Result<Joined, String>) {
        let language = self.window.language;
        match result {
            Ok(joined) => {
                self.place(joined.name, None, *joined.document);
                let notes = joined.notes.iter().map(|note| note.get(language));
                let notes: Vec<&str> = notes.collect();
                if !notes.is_empty() {
                    // Сообщение остаётся, пока его не закроют: часть отличий надо
                    // сверить вручную.
                    self.complain(&notes.join(". "));
                }
            }
            Err(reason) => self.complain(&reason),
        }
    }
}

fn joined_name(name: &str, kind: Joining, language: Language) -> String {
    match kind {
        Joining::Compare => tr!(language, "Сравнение — {name}", "Comparison — {name}"),
        Joining::Combine => tr!(language, "Объединение — {name}", "Combined — {name}"),
    }
}
