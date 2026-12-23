//! Переход по ссылкам Markdown: к другой заметке, файлу рядом или заголовку.

use std::path::PathBuf;

use egui::Context;
use ro_documents::OpenDocument;
use ro_i18n::{Localize, Phrase, tr};
use ro_markdown::{NoteFile, NoteLink, note_link};
use ro_shell::{Jump, TabId, jump};

use crate::app::App;
use crate::dialogs::Question;
use crate::jobs::Report;

/// Файл, который открывается по ссылке, и место в нём.
pub type Landing = (PathBuf, Option<String>);

/// Файлы без расширения в ссылке — это заметки.
const EXTENSIONS: [&str; 2] = ["md", "markdown"];

impl App {
    /// Ссылка в сеть требует подтверждения, файл рядом открывается вкладкой.
    pub(crate) fn open_link(&mut self, ctx: &Context, address: String) {
        let language = self.window.language;
        let active = self.window.active();
        let note = active.filter(|tab| matches!(tab.document, OpenDocument::Markdown(_)));
        if let Some(name) = address.strip_prefix('#')
            && active.is_some_and(|tab| matches!(tab.document, OpenDocument::Writer(_)))
        {
            let edit = ro_writer::BookmarkEdit::Select(name.to_owned());
            return self.edit(&ro_shell::Action::Mark(edit));
        }
        let link = note.and_then(|tab| Some((tab, note_link(&address)?)));
        let Some((tab, NoteLink { file, place })) = link else {
            return self.ask(ctx, Question::Link(address));
        };
        let id = tab.id();
        let Some(file) = file else {
            return self.show_place(id, &place.unwrap_or_default());
        };
        let Some(source) = &tab.source else {
            return self.complain(language.pick(
                "сохраните заметку: ссылки на другие файлы считаются от её папки",
                "save the note first: links to other files start from its folder",
            ));
        };
        let document = source.path.clone();
        let title = Phrase::new("Поиск заметки", "Looking for the note");
        self.jobs.start(title, None, move || {
            let found = match &file {
                NoteFile::Name(name) => ro_storage::find_note(&document, name),
                NoteFile::Path(path) => ro_storage::locate_beside(&document, path, &EXTENSIONS),
            };
            let (NoteFile::Name(name) | NoteFile::Path(name)) = file;
            Report::Note(match found {
                Ok(path) => Ok((path, place)),
                Err(ro_storage::StorageError::NotFound(_)) => Err(tr!(
                    language,
                    "«{name}» нет рядом с заметкой",
                    "“{name}” is not next to the note"
                )),
                Err(error) => Err(error.localize(language)),
            })
        });
    }

    pub(crate) fn note_found(&mut self, result: Result<Landing, String>) {
        match result {
            Ok((path, place)) => {
                self.landing = place.map(|place| (path.clone(), place));
                self.enqueue(vec![path]);
            }
            Err(reason) => self.complain(&reason),
        }
    }

    /// Показывает место, к которому вела ссылка, когда файл уже открыт.
    pub(crate) fn land(&mut self) {
        let known = self.landing.take();
        let Some((path, place)) = known else {
            return;
        };
        match self.window.find(&path) {
            Some(id) => self.show_place(id, &place),
            None => self.landing = Some((path, place)),
        }
    }

    fn show_place(&mut self, id: TabId, place: &str) {
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        let OpenDocument::Markdown(opened) = &tab.document else {
            // Место в файле LaTeX — смещение в байтах.
            if let (OpenDocument::Latex(_), Ok(at)) = (&tab.document, place.parse()) {
                self.show_offset(id, at);
            }
            return;
        };
        match ro_markdown::place_of(opened.session.model(), place) {
            Some(at) => {
                jump(&mut tab.document, Jump::Offset(at));
                self.wants_focus = true;
            }
            None => self.complain(&tr!(
                language,
                "в заметке нет места «{place}»",
                "the note has no place “{place}”"
            )),
        }
    }
}
