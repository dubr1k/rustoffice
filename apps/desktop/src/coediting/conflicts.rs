//! Правки, которые не сошлись: список для человека и его версия документа.

use egui::{RichText, ScrollArea, Ui};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase, tr};
use ro_session::{Clash, Loss};
use ro_view_kit::Kit;

/// Старые случаи уходят: разбирают обычно последние.
const MAX_CONFLICTS: usize = 200;

pub struct Conflict {
    label: Phrase,
    loss: Loss,
    /// Чья правка. `None` — своя.
    author: Option<String>,
}

#[derive(Default)]
pub struct Conflicts {
    all: Vec<Conflict>,
    /// Документ с моими правками до слияния с чужими.
    pub own_version: Option<Box<OpenDocument>>,
}

/// Чего хочет человек.
#[derive(Clone, Copy)]
pub enum Choice {
    /// Открыть мою версию отдельной вкладкой.
    Open,
    Clear,
}

impl Conflicts {
    pub fn add(&mut self, clash: &Clash, author: Option<String>) {
        if self.all.len() == MAX_CONFLICTS {
            self.all.remove(0);
        }
        self.all.push(Conflict {
            label: clash.label,
            loss: clash.loss,
            author,
        });
    }

    pub fn clear(&mut self) {
        *self = Self::default();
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

pub fn show(ui: &mut Ui, kit: &Kit, own: &Conflicts) -> Option<Choice> {
    if own.all.is_empty() {
        return None;
    }
    let language = kit.language;
    ui.separator();
    let title = language.pick("Правки, которые не сошлись", "Edits that did not agree");
    ui.label(RichText::new(title).strong());
    let area = ScrollArea::vertical()
        .id_salt("conflicts")
        .max_height(140.0);
    area.auto_shrink([false, true]).show(ui, |ui| {
        for item in own.all.iter().rev() {
            let text = sentence(item.label, item.loss, language);
            ui.label(match &item.author {
                Some(name) => format!("{name}: {text}"),
                None => text,
            });
        }
    });
    let mut choice = None;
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
        if ui.button(title).clicked() {
            choice = Some(Choice::Clear);
        }
    });
    choice
}
