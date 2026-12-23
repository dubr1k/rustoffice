//! Личный словарь. Хранится только на этом компьютере.

use std::path::{Path, PathBuf};

use ro_i18n::Phrase;
use ro_spelling::Own;
use ro_storage::read;

use crate::app::App;
use crate::jobs::Report;
use crate::settings;

const MAX_BYTES: u64 = 4 * 1024 * 1024;

fn place(folder: &Path) -> PathBuf {
    folder.join("words.json")
}

/// Повреждённый словарь не мешает запуску.
pub fn load(folder: &Path) -> Own {
    let bytes = read(&place(folder), MAX_BYTES).unwrap_or_default();
    let words: Vec<String> = serde_json::from_slice(&bytes).unwrap_or_default();
    Own::new(words)
}

impl App {
    /// Готовит проверку к кадру: словари, настройку и слово под курсором.
    pub(crate) fn prepare_proof(&mut self, ctx: &egui::Context) {
        let is_on = self.shared.settings.marks_mistakes;
        self.window.marks_mistakes = is_on;
        let proof = &mut self.shared.kit.proof;
        proof.is_on = is_on;
        proof.unfinished = None;
        let Some(tab) = self.window.active() else {
            return;
        };
        if (is_on || self.proofer.is_some()) && proof.prepare(ctx) && is_on {
            proof.unfinished = ro_shell::spelling::unfinished(&tab.document);
        }
    }

    /// Записывает словарь в фоне, если он изменился. После сбоя запись
    /// повторится при следующем изменении.
    pub(crate) fn remember_words(&mut self) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let shared = &mut self.shared;
        if shared.is_storing_words || shared.stored_words == *shared.kit.proof.own() {
            return;
        }
        shared.stored_words = shared.kit.proof.own().clone();
        shared.is_storing_words = true;
        let words: Vec<String> = shared.stored_words.iter().map(str::to_owned).collect();
        let language = self.window.language;
        let title = Phrase::new("Личный словарь", "Personal dictionary");
        shared.jobs.start(title, None, move || {
            Report::Words(settings::store(&place(&folder), &words, language))
        });
    }
}
