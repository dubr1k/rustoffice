//! Поля Writer: правка готовится в фоне, потому что номера страниц даёт
//! вёрстка всего документа.

use ro_documents::OpenDocument;
use ro_i18n::{Localize, Phrase};
use ro_shell::{Lost, Target};
use ro_writer::{FieldEdit, WriterTransaction};

use crate::app::App;
use crate::jobs::Report;

const OUTDATED: Phrase = Phrase::new(
    "документ изменился, пока обновлялись поля, повторите",
    "the document changed while fields were being updated, try again",
);

impl App {
    pub(crate) fn edit_fields(&mut self, edit: FieldEdit) {
        let language = self.window.language;
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        let target = tab.target();
        // У нового документа имени файла ещё нет.
        let name = tab
            .source
            .as_ref()
            .and_then(|source| source.path.file_name());
        let name = name.unwrap_or_default().to_string_lossy().into_owned();
        ro_export::surround(
            &mut tab.document,
            &name,
            language,
            ro_host::utc_offset_minutes(),
        );
        let OpenDocument::Writer(opened) = &tab.document else {
            return;
        };
        let model = opened.session.model().clone();
        let selection = *opened.session.selection();
        let title = Phrase::new("Обновление полей", "Updating fields");
        self.jobs.start(title, None, move || {
            let edit = model.edit_fields(&selection, &edit);
            let edit = edit.map_err(|error| error.localize(language));
            Report::Fields(target, edit.map(Box::new))
        });
    }

    pub(crate) fn fields_ready(
        &mut self,
        target: &Target,
        result: Result<Box<WriterTransaction>, String>,
    ) {
        let language = self.window.language;
        let done = match (result, self.window.resolve(target)) {
            (_, Err(Lost::Closed)) => Ok(()),
            (Ok(_), Err(Lost::Outdated)) => Err(OUTDATED.get(language).to_owned()),
            (Err(reason), _) => Err(reason),
            (Ok(edit), Ok(tab)) => match &mut tab.document {
                // Верные поля правки не требуют, и отменять было бы нечего.
                OpenDocument::Writer(opened) if !edit.operations.is_empty() => {
                    let done = opened.session.commit(*edit);
                    done.map_err(|error| error.localize(language))
                }
                _ => Ok(()),
            },
        };
        if let Err(reason) = done {
            self.complain(&reason);
        }
        self.wants_focus = true;
    }
}
