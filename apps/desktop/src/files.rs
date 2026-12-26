//! Открытие, сохранение и закрытие документов.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::Context;
use rfd::AsyncFileDialog;
use ro_automation::Occasion;
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Phrase, tr};
use ro_shell::{Loaded, Refusal, SaveJob, Saved, Source, TabId, load, save};
use ro_storage::Draft;

use crate::app::App;
use crate::dialogs::{Question, sentence};
use crate::jobs::{Report, wait};
use crate::keys;
use crate::macros::After;
use crate::passwords::Closed;
use crate::request::Request;
use crate::views::View;

const OPEN: Phrase = Phrase::new("Открытие файла", "Opening a file");
const SAVE: Phrase = Phrase::new("Сохранение", "Saving");

impl App {
    /// Ставит файлы в очередь. Пользователь ждёт, что увидит их.
    pub(crate) fn enqueue(&mut self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            self.is_typing_on = false;
            self.queue.extend(files);
        }
    }

    /// Замечает набор, который пользователь продолжил, не дожидаясь файлов.
    /// Пробел, которым листают страницы, набором не считается.
    pub(crate) fn notice_typing(&mut self, ctx: &Context) {
        let is_editable = self.window.active().is_some_and(|tab| {
            tab.document.kind() != DocumentKind::Pdf && tab.document.read_only().is_none()
        });
        let is_waiting = self.is_opening || !self.queue.is_empty();
        if is_waiting && (is_editable || ctx.text_edit_focused()) {
            self.is_typing_on |= ctx.input(|input| input.events.iter().any(keys::is_text));
        }
    }

    /// Открывает следующий файл из очереди.
    pub(crate) fn open_next(&mut self, ctx: &Context) {
        while !self.is_opening
            && let Some(path) = self.queue.pop_front()
        {
            self.open_file(ctx, path);
        }
    }

    fn open_file(&mut self, ctx: &Context, path: PathBuf) {
        let known = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if let Some(id) = self.window.find(&known) {
            if !self.is_typing_on {
                self.submit(ctx, Request::Activate(id));
            }
            self.note_file(&known);
            self.land();
            return;
        }
        if self.is_open_elsewhere(&known) {
            self.note_file(&known);
            return self.go_elsewhere(&known);
        }
        let (options, language) = (self.options(), self.window.language);
        self.is_opening = true;
        self.jobs.start(OPEN, None, move || {
            let loaded = load(&path, &options, language).map(Box::new);
            Report::Opened(path, loaded)
        });
    }

    pub(crate) fn opened(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        result: Result<Box<Loaded>, Refusal>,
    ) {
        self.is_opening = false;
        match result {
            Ok(loaded) => {
                self.unlocking = None;
                self.note_file(&loaded.source.path);
                // Тот же файл мог открыться дважды, пока шёл разбор.
                if let Some(id) = self.window.find(&loaded.source.path) {
                    if !self.is_typing_on {
                        self.window.activate(id);
                        self.wants_focus = true;
                    }
                } else if self.is_open_elsewhere(&loaded.source.path) {
                    return self.go_elsewhere(&loaded.source.path);
                } else {
                    let Loaded {
                        name,
                        source,
                        document,
                    } = *loaded;
                    let id = self.place(name, Some(source), document);
                    self.restore_pdf_view(id);
                }
                self.land();
            }
            Err(refusal) => {
                if !refusal.is_locked {
                    self.landing = None;
                }
                self.refused(ctx, Closed::File(path), refusal);
            }
        }
    }

    pub(crate) fn not_opened(&mut self, path: &Path, reason: &str) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let reason = sentence(reason);
        self.complain(&tr!(
            self.window.language,
            "«{name}» не открыт. {reason}",
            "“{name}” was not opened. {reason}"
        ));
    }

    /// Показывает открытый документ. Если пользователь тем временем набирает
    /// текст, вкладка встаёт в конец и не забирает его.
    pub(crate) fn place(
        &mut self,
        name: String,
        source: Option<Source>,
        document: OpenDocument,
    ) -> TabId {
        let current = self.window.active_id();
        let id = self.window.open(name, source, document);
        match current {
            Some(current) if self.is_typing_on => {
                self.window.reorder(id, self.window.tabs().len() - 1);
                self.window.activate(current);
            }
            _ => self.wants_focus = true,
        }
        id
    }

    pub(crate) fn pick_files(&mut self) {
        let language = self.window.language;
        let all = DocumentKind::ALL.into_iter();
        let all: Vec<&str> = all.flat_map(DocumentKind::readable).collect();
        let mut dialog = AsyncFileDialog::new()
            .set_title(language.pick("Открыть", "Open"))
            .add_filter(language.pick("Документы", "Documents"), &all);
        for kind in DocumentKind::ALL {
            dialog = dialog.add_filter(kind.name().get(language), &kind.readable());
        }
        let picked = dialog.pick_files();
        let title = Phrase::new("Выбор файла", "Choosing a file");
        self.jobs.start(title, None, move || {
            let files = wait(picked).unwrap_or_default();
            Report::Picked(files.iter().map(|file| file.path().to_owned()).collect())
        });
    }

    /// Спрашивает, куда записать копию.
    pub(crate) fn pick_place(&mut self, ctx: &Context, id: TabId) {
        let occasion = Occasion::Save { is_elsewhere: true };
        if !self.announce(ctx, id, occasion, After::Place(id)) {
            self.choose_place(id);
        }
    }

    pub(crate) fn choose_place(&mut self, id: TabId) {
        let language = self.window.language;
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let kind = tab.document.kind();
        // Файл с макросами и файл без них Office различает по расширению.
        let own = tab.document.plain_extension();
        let fits = |own: &&&str| tab.document.fits(own);
        let known: Vec<&str> = kind.extensions().iter().filter(fits).copied().collect();
        let name = Path::new(&tab.name);
        let extension = name.extension().unwrap_or_default().to_string_lossy();
        let name = match tab.document.fits(&extension) {
            true => name.to_owned(),
            false => name.with_extension(own),
        };
        let mut dialog = AsyncFileDialog::new()
            .set_title(language.pick("Сохранить копию", "Save a copy"))
            .set_file_name(name.to_string_lossy())
            .add_filter(kind.name().get(language), &known);
        if let Some(folder) = tab.home().and_then(|source| source.path.parent()) {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.save_file();
        let title = Phrase::new("Выбор файла", "Choosing a file");
        self.jobs.start(title, None, move || {
            let path = wait(picked).map(|file| file.path().to_owned());
            Report::Place(id, path.map(|path| with_extension(path, kind, own)))
        });
    }

    pub(crate) fn save_active(&mut self, ctx: &Context) {
        if let Some(id) = self.window.active_id() {
            // Ячейка с ошибкой остаётся на экране, остальное записывается.
            self.settle(id);
            self.save(ctx, id, false);
        }
    }

    /// `is_agreed` — о потере подписи пользователь уже знает.
    pub(crate) fn save(&mut self, ctx: &Context, id: TabId, is_agreed: bool) {
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        if self.writing.contains(&id) {
            self.save_again.push(id);
            return;
        }
        let Some(job) = SaveJob::in_place(tab) else {
            return self.pick_place(ctx, id);
        };
        if !tab.document.is_dirty() {
            return;
        }
        let place = tab.source.as_ref().and_then(|own| own.path.extension());
        if !tab
            .document
            .fits(&place.unwrap_or_default().to_string_lossy())
        {
            let text = tr!(
                self.window.language,
                "Документ сохраняется как .{}: Office различает файлы с макросами и без них по расширению.",
                "The document is saved as .{}: Office tells files with macros from files without them by the extension.",
                tab.document.plain_extension()
            );
            self.say(ctx, text);
            return self.pick_place(ctx, id);
        }
        if tab.document.traits().is_signed && !is_agreed {
            return self.ask(ctx, Question::Signed(id));
        }
        let occasion = Occasion::Save {
            is_elsewhere: false,
        };
        if !self.announce(ctx, id, occasion, After::Save(id)) {
            self.write(id, job);
        }
    }

    /// Записывает документ после ответа его кода.
    pub(crate) fn write_in_place(&mut self, id: TabId) {
        if let Some(job) = self.window.tab(id).and_then(SaveJob::in_place) {
            self.write(id, job);
        }
    }

    pub(crate) fn save_copy(&mut self, id: TabId, path: PathBuf) {
        if let Some(tab) = self.window.tab(id) {
            let job = SaveJob::copy_to(tab, path);
            self.write(id, job);
        }
    }

    fn write(&mut self, id: TabId, job: SaveJob) {
        let language = self.window.language;
        let job = job.with_history(self.recorded());
        self.writing.push(id);
        self.jobs
            .start(SAVE, None, move || Report::Saved(id, save(&job, language)));
    }

    pub(crate) fn saved(&mut self, ctx: &Context, id: TabId, result: Result<Saved, String>) {
        let language = self.window.language;
        if let Some(place) = self.writing.iter().position(|other| *other == id) {
            self.writing.remove(place);
        }
        let is_wanted = self.save_again.contains(&id);
        self.save_again.retain(|other| *other != id);
        if self.window.tab(id).is_none() {
            // Вкладку закрыли без сохранения. Остальные документы ждут очереди.
            return self.save_next(ctx);
        }
        match result {
            Ok(saved) => {
                self.note_file(&saved.stored.path);
                let Some(tab) = self.window.tab_mut(id) else {
                    return;
                };
                tab.saved(&saved);
                if self
                    .history
                    .as_ref()
                    .is_some_and(|history| history.follows(id))
                {
                    self.history = None;
                }
                if let Some(recovery) = &self.recovery
                    && !tab.document.is_dirty()
                {
                    recovery.forget(tab);
                }
                let is_dirty = tab.document.is_dirty();
                let name = tab.name.clone();
                if is_wanted && is_dirty {
                    return self.save(ctx, id, true);
                }
                let is_broken = self.views.get(&id).is_some_and(View::is_broken);
                if let Some(reason) = &saved.history_error {
                    self.complain(&tr!(
                        language,
                        "«{name}» сохранён, но версия не попала в историю: {reason}",
                        "“{name}” is saved, but the version did not get into the history: {reason}"
                    ));
                } else if saved.stored.origin_mark_dropped {
                    self.complain(&tr!(
                        language,
                        "«{name}» сохранён без отметки Windows о файле из интернета: папка её не хранит. Office откроет файл без защищённого просмотра",
                        "“{name}” is saved without the Windows mark of a downloaded file because the folder cannot keep it. Office will open the file without Protected View"
                    ));
                } else if is_broken {
                    self.complain(&tr!(
                        language,
                        "«{name}» сохранён без ячейки, в которой осталась ошибка",
                        "“{name}” is saved without the cell that still has an error"
                    ));
                } else if self.unfinished(id).is_some() {
                    self.complain(&tr!(
                        language,
                        "«{name}» сохранён без недописанного текста в панели свойств",
                        "“{name}” is saved without the unfinished text in the properties panel"
                    ));
                } else {
                    self.say(
                        ctx,
                        tr!(language, "«{name}» сохранён.", "“{name}” is saved."),
                    );
                }
                if let Some(place) = self.closing.iter().position(|other| *other == id) {
                    self.closing.remove(place);
                    self.close(ctx, id);
                    if self.window.tab(id).is_some() {
                        // За время записи появились новые правки.
                        return self.keep_open();
                    }
                    self.save_next(ctx);
                }
            }
            Err(reason) => {
                self.keep_open();
                self.window.activate(id);
                self.ask(ctx, Question::NotSaved(id, reason));
            }
        }
    }

    pub(crate) fn restore(&mut self, draft: Draft) {
        let Some(recovery) = self.recovery.clone() else {
            return;
        };
        let (options, language) = (self.options(), self.window.language);
        let title = Phrase::new("Восстановление", "Recovery");
        self.jobs.start(title, None, move || {
            let result = Arc::as_ref(&recovery).restore(&draft, &options, language);
            Report::Restored(Box::new(draft), result.map(Box::new))
        });
    }
}

/// Дописывает расширение, если пользователь его не указал.
fn with_extension(path: PathBuf, kind: DocumentKind, own: &str) -> PathBuf {
    let known = path.extension().map(|text| text.to_ascii_lowercase());
    let is_known = known.is_some_and(|known| {
        let mut all = kind.extensions().iter();
        all.any(|extension| known == *extension)
    });
    if is_known {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".");
    name.push(own);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_is_added_once() {
        let add = |path: &str| with_extension(path.into(), DocumentKind::Writer, "docx");
        assert_eq!(add("/a/отчёт"), Path::new("/a/отчёт.docx"));
        assert_eq!(add("/a/отчёт.DOCX"), Path::new("/a/отчёт.DOCX"));
        assert_eq!(add("/a/v1.2"), Path::new("/a/v1.2.docx"));
    }
}
