//! Страницы PDF из других файлов и в другие файлы.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rfd::AsyncFileDialog;
use ro_documents::{OpenDocument, OpenOptions, read_pages};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_pdf::Import;
use ro_shell::{PageExport, Target, actions};
use ro_tasks::Cancel;

use crate::app::App;
use crate::dialogs::sentence;
use crate::jobs::{Report, wait};

const CHOOSING: Phrase = Phrase::new("Выбор файла", "Choosing a file");

impl App {
    /// Выбирает файлы, страницы которых встанут после выделенных.
    pub(crate) fn pick_pages(&mut self) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        let (target, at) = (tab.target(), opened.session.selection().pages().end);
        let (language, options) = (self.window.language, self.options());
        let picked = AsyncFileDialog::new()
            .set_title(language.pick("Вставить страницы", "Insert pages"))
            .add_filter("PDF", &["pdf"])
            .pick_files();
        self.jobs.start(CHOOSING, None, move || {
            let files = wait(picked).unwrap_or_default();
            let load = |file: &rfd::FileHandle| load(file.path(), &options, language).map(Arc::new);
            match files.is_empty() {
                true => Report::Picked(Vec::new()),
                false => Report::Pages(target, at, files.iter().map(load).collect()),
            }
        });
    }

    pub(crate) fn place_pages(
        &mut self,
        target: &Target,
        at: usize,
        result: Result<Vec<Arc<Import>>, String>,
    ) {
        let sources = match result {
            Ok(sources) => sources,
            Err(reason) => return self.complain(&reason),
        };
        if !self.is_still_open(target) {
            return;
        }
        let language = self.window.language;
        let Some(tab) = self.window.tab_mut(target.tab) else {
            return;
        };
        if let Err(reason) = actions::insert_pages(&mut tab.document, at, sources, language) {
            self.complain(&reason);
        }
        if self.window.active_id() == Some(target.tab) {
            self.wants_focus = true;
        }
    }

    /// Записывает выделенные страницы в отдельный файл.
    pub(crate) fn extract_pages(&mut self) {
        let language = self.window.language;
        let Some((export, stem, folder)) = self.export() else {
            return;
        };
        let Some(OpenDocument::Pdf(opened)) = self.window.active().map(|tab| &tab.document) else {
            return;
        };
        let pages: Vec<usize> = opened.session.selection().pages().collect();
        let numbers = match pages.as_slice() {
            [first, .., last] => format!("{}-{}", first + 1, last + 1),
            [page] => (page + 1).to_string(),
            [] => return,
        };
        let mut dialog = AsyncFileDialog::new()
            .set_title(language.pick("Сохранить страницы отдельно", "Save pages separately"))
            .set_file_name(format!("{stem}-{numbers}.pdf"))
            .add_filter("PDF", &["pdf"]);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.save_file();
        let title = Phrase::new("Сохранение страниц", "Saving pages");
        self.jobs.start(title, None, move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let path = file.path().with_extension("pdf");
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let done = export.write(&pages, &path, language);
            Report::Exported(done.map(|()| {
                tr!(
                    language,
                    "Страницы сохранены в «{name}».",
                    "The pages are saved in “{name}”."
                )
            }))
        });
    }

    /// Записывает каждую страницу в свой файл в выбранной папке.
    pub(crate) fn split_pages(&mut self) {
        let language = self.window.language;
        let Some((export, stem, folder)) = self.export() else {
            return;
        };
        let title = language.pick("Папка для страниц", "Folder for the pages");
        let mut dialog = AsyncFileDialog::new().set_title(title);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.pick_folder();
        let cancel = Cancel::new();
        let title = Phrase::new("Разделение по страницам", "Splitting into pages");
        self.jobs.start(title, Some(cancel.clone()), move || {
            let Some(folder) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let paths = match export.names(folder.path(), &stem, language) {
                Ok(paths) => paths,
                Err(reason) => return Report::Exported(Err(reason)),
            };
            let count = paths.len();
            for (page, path) in paths.iter().enumerate() {
                if cancel.is_cancelled() {
                    let text = tr!(
                        language,
                        "Разделение остановлено. Записано файлов: {page} из {count}.",
                        "Splitting is stopped. Files written: {page} of {count}."
                    );
                    return Report::Exported(Ok(text));
                }
                if let Err(reason) = export.write_page(page, path, language) {
                    let (number, reason) = (page + 1, sentence(&reason));
                    let text = tr!(
                        language,
                        "Страница {number} не записана, записано файлов: {page} из {count}. {reason}",
                        "Page {number} was not written, files written: {page} of {count}. {reason}"
                    );
                    return Report::Exported(Err(text));
                }
            }
            let text = tr!(
                language,
                "Документ разделён. Файлов: {count}.",
                "The document is split. Files: {count}."
            );
            Report::Exported(Ok(text))
        });
    }

    /// Снимок активного документа, имя без расширения и папка файла.
    fn export(&self) -> Option<(PageExport, String, Option<PathBuf>)> {
        let tab = self.window.active()?;
        let stem = Path::new(&tab.name).file_stem()?.to_string_lossy();
        let source = tab.source.as_ref();
        let folder = source.and_then(|source| Some(source.path.parent()?.to_owned()));
        Some((PageExport::new(tab), stem.into_owned(), folder))
    }
}

fn load(path: &Path, options: &OpenOptions, language: Language) -> Result<Import, String> {
    let work = || -> Result<Import, String> {
        let bytes = ro_storage::read(path, options.limits.max_file_bytes);
        let bytes = bytes.map_err(|error| error.localize(language))?;
        read_pages(bytes, options.limits).map_err(|error| error.localize(language))
    };
    work().map_err(|reason| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let reason = sentence(&reason);
        tr!(
            language,
            "Страницы из «{name}» не вставлены. {reason}",
            "Pages from “{name}” were not inserted. {reason}"
        )
    })
}
