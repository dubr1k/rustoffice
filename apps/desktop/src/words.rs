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

/// Локальные слова доступны только владельцу окна.
#[derive(Default)]
pub(crate) struct Dictionary {
    pub visible: bool,
    query: String,
}

impl Dictionary {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        kit: &ro_view_kit::Kit,
        output: &mut Vec<crate::request::Request>,
    ) {
        use crate::request::Request;
        use ro_i18n::tr;
        let l = kit.language;
        let words = kit.proof.own();
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(l.pick("Личный словарь", "Personal dictionary"));
            ui.weak(l.pick(
                "Русский и английский (США) · без сети",
                "Russian and US English · offline",
            ));
            let hint = l.pick("Найти или добавить слово", "Find or add a word");
            let field = ro_view_kit::singleline(&mut self.query)
                .desired_width(210.)
                .hint_text(hint);
            let field = ui.add(field).accessible_name(hint);
            let word = self.query.trim();
            let valid = !words.has(word) && ro_spelling::words(word).next() == Some(0..word.len());
            let add = egui::Button::new(l.pick("Добавить слово", "Add word"));
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.add_enabled(valid, add).clicked() || (valid && enter) {
                output.push(Request::LearnWord(word.to_owned()));
                self.query.clear();
            }
        });
        let filter = self.query.trim().to_lowercase();
        let mut matches = words
            .iter()
            .filter(|word| word.contains(&filter))
            .peekable();
        if words.is_empty() {
            ui.weak(l.pick(
                "Вы пока не добавили ни одного слова.",
                "No personal words yet.",
            ));
        } else if matches.peek().is_none() {
            ui.weak(l.pick("Совпадений нет", "No matches"));
        } else {
            egui::ScrollArea::vertical()
                .max_height(110.)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for word in matches.by_ref().take(100) {
                            let label = tr!(l, "Убрать «{word}»", "Remove “{word}”");
                            if ui.button(label).clicked() {
                                output.push(Request::ForgetWord(word.to_owned()));
                            }
                        }
                        if matches.next().is_some() {
                            ui.weak(l.pick(
                                "Показаны первые 100 слов. Уточните поиск.",
                                "Showing the first 100 words. Refine the search.",
                            ));
                        }
                    });
                });
        }
    }
}
