//! Правки, которые не сошлись: список для человека и его версия документа.

use std::collections::VecDeque;

use egui::{RichText, ScrollArea, Ui};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase, tr};
use ro_session::{Clash, Loss, Replacement};
use ro_view_kit::Kit;

/// Старые случаи уходят: разбирают обычно последние.
const MAX_CONFLICTS: usize = 200;

pub struct Conflict {
    label: Phrase,
    loss: Loss,
    /// Чья правка. `None` — своя.
    author: Option<String>,
    replacement: Option<Replacement>,
    address: Option<String>,
}

#[derive(Default)]
pub struct Conflicts {
    all: VecDeque<Conflict>,
    truncated: bool,
    /// Документ с моими правками до слияния с чужими.
    pub own_version: Option<Box<OpenDocument>>,
}

/// Чего хочет человек.
#[derive(Clone, Copy)]
pub enum Choice {
    /// Открыть мою версию отдельной вкладкой.
    Open,
    Keep(Replacement),
    Restore(Replacement),
    Clear,
}

impl Conflicts {
    pub fn add(&mut self, clash: &Clash, author: Option<String>, address: Option<String>) {
        if self.all.len() == MAX_CONFLICTS {
            self.all.pop_front();
            self.truncated = true;
        }
        self.all.push_back(Conflict {
            label: clash.label,
            loss: clash.loss,
            author,
            replacement: clash.replacement,
            address,
        });
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.truncated = false;
    }

    pub fn can_restore(&self, id: Replacement) -> bool {
        self.all.iter().any(|entry| entry.replacement == Some(id))
    }

    pub fn resolve(&mut self, id: Replacement) {
        self.all.retain(|entry| entry.replacement != Some(id));
    }
}

/// Что произошло с правкой.
pub fn sentence(label: Phrase, loss: Loss, language: Language) -> String {
    let label = label.get(language);
    match loss {
        Loss::Replaced => tr!(
            language,
            "«{label}»: это же место изменил другой участник, осталась эта правка.",
            "“{label}”: another participant changed the same place, this edit stays."
        ),
        Loss::Removed => tr!(
            language,
            "«{label}»: правка не вошла, её место удалили.",
            "“{label}”: the edit was dropped, its place was deleted."
        ),
        Loss::Rejected => tr!(
            language,
            "«{label}»: правка не вошла, документ вокруг неё изменился.",
            "“{label}”: the edit was dropped, the document around it has changed."
        ),
    }
}

impl Conflict {
    fn message(&self, language: Language) -> String {
        let text = sentence(self.label, self.loss, language);
        let text = match self.replacement {
            Some(id) => {
                let step = id.step() + 1;
                let place = id.place();
                let location = match &self.address {
                    Some(cell) => tr!(language, "Исходный адрес {cell}", "Original address {cell}"),
                    None => tr!(
                        language,
                        "Запись {place}, шаг {step}",
                        "Record {place}, step {step}"
                    ),
                };
                format!("{location} · {text}")
            }
            None => text,
        };
        match &self.author {
            Some(name) => format!("{name}: {text}"),
            None => text,
        }
    }
}

pub fn show(ui: &mut Ui, kit: &Kit, own: &Conflicts) -> Option<Choice> {
    if own.all.is_empty() && !own.truncated && own.own_version.is_none() {
        return None;
    }
    let language = kit.language;
    ui.separator();
    let title = language.pick("Правки, которые не сошлись", "Edits that did not agree");
    ui.label(RichText::new(title).strong());
    if own.truncated {
        ui.label(tr!(
            language,
            "Список хранит последние {MAX_CONFLICTS} конфликтов. Более ранние пропущены.",
            "Only the last {MAX_CONFLICTS} conflicts are kept. Earlier ones have been omitted."
        ));
    }
    let area = ScrollArea::vertical()
        .id_salt("conflicts")
        .max_height(140.0);
    let mut choice = None;
    area.auto_shrink([false, true]).show(ui, |ui| {
        for item in own.all.iter().rev() {
            ui.label(item.message(language));
            if let Some(id) = item.replacement {
                ui.push_id(id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(language.pick("Оставить текущее", "Keep current")).clicked() {
                            choice = Some(Choice::Keep(id));
                        }
                        if ui.button(language.pick("Вернуть прежнее", "Restore previous"))
                            .on_hover_text(language.pick(
                                "Вернуть значение до этой правки для всех участников. Решение можно отменить.",
                                "Restore the value before this edit for everyone. You can undo this decision.",
                            )).clicked() {
                            choice = Some(Choice::Restore(id));
                        }
                    });
                });
            }
        }
    });
    ui.horizontal(|ui| {
        if own.own_version.is_some() {
            let title = language.pick("Открыть мою версию", "Open my version");
            let hint = language.pick(
                "Документ с вашими правками до слияния откроется отдельной вкладкой: нужное можно перенести оттуда",
                "The document with your edits before the merge opens in a separate tab, so that you can bring over what you need",
            );
            if ui.button(title).on_hover_text(hint).clicked() {
                choice = Some(Choice::Open);
            }
        }
        let title = language.pick("Очистить список", "Clear the list");
        if (!own.all.is_empty() || own.truncated) && ui.button(title).clicked() {
            choice = Some(Choice::Clear);
        }
    });
    choice
}

#[cfg(test)]
mod tests;
