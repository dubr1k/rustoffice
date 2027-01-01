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
    replaced_at: Option<u64>,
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
    Keep(u64),
    Restore(u64),
    Clear,
}

impl Conflicts {
    pub fn add(&mut self, clash: &Clash, author: Option<String>, replaced_at: Option<u64>) {
        if self.all.len() == MAX_CONFLICTS {
            self.all.remove(0);
        }
        self.all.push(Conflict {
            label: clash.label,
            loss: clash.loss,
            author,
            replaced_at,
        });
    }

    pub fn clear(&mut self) {
        self.all.clear();
    }

    pub fn can_restore(&self, place: u64) -> bool {
        self.all
            .iter()
            .any(|entry| entry.replaced_at == Some(place))
    }

    pub fn resolve(&mut self, place: u64) {
        self.all.retain(|entry| entry.replaced_at != Some(place));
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
    if own.all.is_empty() && own.own_version.is_none() {
        return None;
    }
    let language = kit.language;
    ui.separator();
    let title = language.pick("Правки, которые не сошлись", "Edits that did not agree");
    ui.label(RichText::new(title).strong());
    let area = ScrollArea::vertical()
        .id_salt("conflicts")
        .max_height(140.0);
    let mut choice = None;
    area.auto_shrink([false, true]).show(ui, |ui| {
        for item in own.all.iter().rev() {
            let text = sentence(item.label, item.loss, language);
            ui.label(match &item.author {
                Some(name) => format!("{name}: {text}"),
                None => text,
            });
            if let Some(place) = item.replaced_at {
                ui.push_id(place, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(language.pick("Оставить текущее", "Keep current")).clicked() {
                            choice = Some(Choice::Keep(place));
                        }
                        if ui.button(language.pick("Вернуть прежнее", "Restore previous"))
                            .on_hover_text(language.pick(
                                "Вернуть значение до этой правки для всех участников. Решение можно отменить.",
                                "Restore the value before this edit for everyone. You can undo this decision.",
                            )).clicked() {
                            choice = Some(Choice::Restore(place));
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
        if !own.all.is_empty() && ui.button(title).clicked() {
            choice = Some(Choice::Clear);
        }
    });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_documents::DocumentKind;
    use ro_session::Lane;

    #[test]
    fn only_a_single_dispute_is_resolved_and_the_offline_copy_survives() {
        let mut conflicts = Conflicts {
            own_version: Some(Box::new(
                OpenDocument::blank(DocumentKind::Sheets, &Default::default()).unwrap(),
            )),
            ..Default::default()
        };
        let clash = Clash {
            author: Lane::HOST,
            label: Phrase::new("Ячейка", "Cell"),
            loss: Loss::Replaced,
        };
        conflicts.add(&clash, None, Some(12));
        conflicts.add(&clash, None, Some(13));
        conflicts.resolve(12);
        assert!(conflicts.can_restore(13));
        assert!(!conflicts.can_restore(12));
        for (language, keep, restore, open) in [
            (
                Language::Russian,
                "Оставить текущее",
                "Вернуть прежнее",
                "Открыть мою версию",
            ),
            (
                Language::English,
                "Keep current",
                "Restore previous",
                "Open my version",
            ),
        ] {
            let kit = Kit::without_fonts(language);
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                show(ui, &kit, &conflicts);
            });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            for label in [keep, restore, open] {
                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, node)| node.role() == egui::accesskit::Role::Button
                            && node.label() == Some(label)),
                    "{label}"
                );
            }
        }
        conflicts.clear();
        assert!(!conflicts.can_restore(13));
        assert!(conflicts.own_version.is_some());
    }
}
