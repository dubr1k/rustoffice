//! Шаблоны: готовые заготовки и свои файлы из папки данных программы.

use std::fs;
use std::path::{Path, PathBuf};

use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Phrase, tr};
use ro_shell::{SaveJob, TabId, from_template, save};
use ro_templates::Template;

use crate::agents::Presentation;
use crate::app::App;
use crate::jobs::Report;

/// Своих шаблонов в списке. Остальные лежат в папке, но не показываются.
const MAX_OWN: usize = 100;

/// Из чего создать документ.
#[derive(Debug, Clone)]
pub enum Origin {
    Ready(&'static Template),
    Own(PathBuf),
}

fn folder(state: &Path) -> PathBuf {
    state.join("templates")
}

/// Вид документа по расширению файла.
pub fn kind(path: &Path) -> Option<DocumentKind> {
    let extension = path.extension()?.to_ascii_lowercase();
    DocumentKind::ALL.into_iter().find(|kind| {
        let mut known = kind.extensions().iter();
        known.any(|known| extension == *known)
    })
}

/// Свои шаблоны по алфавиту.
pub fn own(state: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder(state)) else {
        return Vec::new();
    };
    let files = entries.filter_map(Result::ok);
    let files = files.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    let paths = files.map(|entry| entry.path());
    let mut paths: Vec<PathBuf> = paths.filter(|path| kind(path).is_some()).collect();
    paths.sort_by_cached_key(|path| title(path).to_lowercase());
    paths.truncate(MAX_OWN);
    paths
}

pub fn title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

/// Свободное имя: прежний шаблон с тем же названием остаётся.
fn free(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.{extension}"));
    let next = (2..).map(|number| folder.join(format!("{stem} {number}.{extension}")));
    let mut all = std::iter::once(first).chain(next);
    all.find(|path| fs::symlink_metadata(path).is_err())
        .unwrap_or_default()
}

impl App {
    pub(crate) fn create_from(&mut self, origin: Origin, brief: Option<Presentation>) {
        let (options, language) = (self.options(), self.window.language);
        let work = Phrase::new("Создание по шаблону", "Creating from a template");
        self.jobs.start(work, None, move || {
            let made = match &origin {
                Origin::Ready(template) => template.build(&options).map(|document| {
                    let (name, extension) =
                        (template.title.get(language), template.kind.extension());
                    (format!("{name}.{extension}"), document)
                }),
                Origin::Own(path) => from_template(path, &options, language),
            };
            Report::Template(made.map(Box::new), brief)
        });
    }

    pub(crate) fn created(
        &mut self,
        result: Result<Box<(String, OpenDocument)>, String>,
        brief: Option<Presentation>,
    ) {
        match result {
            Ok(made) => {
                let (name, document) = *made;
                let id = self.place(name, None, document);
                if let Some(brief) = brief {
                    self.agents.prepare_presentation(id, brief);
                }
            }
            Err(reason) => self.complain(&reason),
        }
    }

    /// Кладёт копию документа в папку шаблонов. Вкладка остаётся прежней.
    pub(crate) fn save_template(&mut self, id: TabId) {
        let language = self.window.language;
        let Some(state) = self.folder.clone() else {
            return self.complain(language.pick(
                "папка данных программы недоступна",
                "the program data folder is not available",
            ));
        };
        let Some(tab) = self.window.tab(id) else {
            return;
        };
        let stem = title(Path::new(&tab.name));
        let folder = folder(&state);
        let place = free(&folder, &stem, tab.document.plain_extension());
        let job = SaveJob::copy_to(tab, place);
        let work = Phrase::new("Сохранение шаблона", "Saving a template");
        self.jobs.start(work, None, move || {
            let ready = fs::create_dir_all(&folder).map_err(|error| error.to_string());
            let saved = ready.and_then(|()| save(&job, language));
            Report::TemplateSaved(saved.map(|saved| title(&saved.stored.path)))
        });
    }

    pub(crate) fn template_saved(&mut self, ctx: &egui::Context, result: Result<String, String>) {
        let language = self.window.language;
        self.refresh_templates();
        match result {
            Ok(name) => self.say(
                ctx,
                tr!(
                    language,
                    "Шаблон «{name}» сохранён.",
                    "Template “{name}” is saved."
                ),
            ),
            Err(reason) => self.complain(&reason),
        }
    }

    /// Удаляет свой шаблон после подтверждения.
    pub(crate) fn delete_template(&mut self, path: &Path) {
        // Стереть можно только то, что показано в списке.
        if self.shared.templates.iter().any(|known| known == path)
            && let Err(error) = fs::remove_file(path)
        {
            self.complain(&error.to_string());
        }
        self.refresh_templates();
    }

    fn refresh_templates(&mut self) {
        self.shared.templates = self.folder.as_deref().map(own).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_name_and_kind_come_from_the_file() {
        assert_eq!(title(Path::new("/a/Отчёт за год.docx")), "Отчёт за год");
        assert_eq!(kind(Path::new("/a/b.XLTX")), Some(DocumentKind::Sheets));
        assert_eq!(kind(Path::new("/a/b.zip")), None);
    }
}
