//! Повторное чтение таблицы в тексте с другой кодировкой или разделителем.

use ro_documents::TableOptions;
use ro_i18n::Phrase;
use ro_shell::{Loaded, Target, load};

use crate::app::App;
use crate::jobs::Report;

const TITLE: Phrase = Phrase::new("Чтение файла", "Reading the file");

impl App {
    pub(crate) fn reread(&mut self, table: TableOptions) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let Some(path) = tab.imported().map(|source| source.path.clone()) else {
            return;
        };
        let (target, language) = (tab.target(), self.window.language);
        let mut options = self.options();
        options.table = table;
        self.jobs.start(TITLE, None, move || {
            let loaded = load(&path, &options, language);
            let loaded = loaded.map(Box::new).map_err(String::from);
            Report::Reread(target, loaded)
        });
    }

    /// Ставит прочитанное заново на место документа, если его не меняли.
    pub(crate) fn read_again(&mut self, target: &Target, result: Result<Box<Loaded>, String>) {
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(reason) => return self.complain(&reason),
        };
        let tab = self.window.tab_mut(target.tab);
        let Some(tab) = tab.filter(|tab| tab.target() == *target && !tab.document.is_dirty())
        else {
            return;
        };
        let old = tab.document.id();
        tab.reread(loaded.source, loaded.document);
        self.inspector.forget(old);
        self.views.remove(&target.tab);
        self.assistant.forget(target.tab);
    }
}
