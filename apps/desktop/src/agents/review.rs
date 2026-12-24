//! Раздел агента в панели помощника: доступ к вкладке и предложенные правки.

use egui::{RichText, ScrollArea, Ui};
use ro_commands::Change;
use ro_i18n::{Language, tr};
use ro_shell::{Command, TabId};
use ro_view_kit::Kit;

use super::{Agents, Offer, Verdict};
use crate::dialogs::sentence;
use crate::request::Request;

/// Столько правок человек просмотрит, остальные показывает счётчик.
const MAX_CHANGES: usize = 200;

/// Возвращает `true`, если предложение заняло всю панель.
pub(crate) fn show(
    ui: &mut Ui,
    kit: &Kit,
    agents: &mut Agents,
    tab: TabId,
    output: &mut Vec<Request>,
    selected: &mut Option<String>,
    folder: Option<&std::path::Path>,
) -> bool {
    let language = kit.language;
    ui.add_space(8.0);
    let offer = agents.offer(tab).is_some();
    let mut is_open = agents.is_open(tab);
    if !offer {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut agents.chooser.shown,
                false,
                language.pick("Модели", "Models"),
            );
            ui.selectable_value(
                &mut agents.chooser.shown,
                true,
                language.pick("Агенты", "Agents"),
            );
        });
    }
    let title = language.pick("Доступ агента к этой вкладке", "Agent access to this tab");
    let about = language.pick(
        "Программы с MCP и командная строка на этом компьютере прочитают документ вместе с несохранёнными правками. Изменить его они могут только с вашего согласия. Доступ действует, пока вкладка открыта.",
        "MCP programs and the command line on this computer can read the document with its unsaved changes. They can change it only with your consent. Access lasts while the tab is open.",
    );
    if ui
        .checkbox(&mut is_open, title)
        .on_hover_text(about)
        .clicked()
    {
        output.push(Command::ShareWithAgents.into());
    }
    if !offer && agents.chooser.shown {
        ui.separator();
        let activity = agents.activity.entry(tab).or_default();
        ScrollArea::vertical()
            .id_salt("harness")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                agents.chooser.show(
                    ui,
                    kit,
                    selected,
                    super::run::Connection::new(folder, tab.value()),
                    if agents.open.contains(&tab) {
                        Some(activity)
                    } else {
                        None
                    },
                );
            });
        return true;
    }
    if let Some(activity) = agents.activity.get(&tab) {
        activity.show(ui, language);
    }
    if is_open && !offer {
        let text = language.pick(
            "Агент прочитает документ с несохранёнными правками. Его предложения появятся здесь.",
            "The agent can read the document with unsaved changes. Its suggestions appear here.",
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    }
    ui.separator();
    let Some(offer) = agents.offer(tab) else {
        return false;
    };
    ScrollArea::vertical()
        .id_salt("agent offer")
        .auto_shrink([false, false])
        .show(ui, |ui| review(ui, kit, offer, output));
    true
}

fn review(ui: &mut Ui, kit: &Kit, offer: &Offer, output: &mut Vec<Request>) {
    let language = kit.language;
    let title = language.pick("Агент предлагает правки", "An agent suggests changes");
    ui.label(RichText::new(title).strong());
    if let Some(note) = &offer.draft.note {
        // Слова агента, а не программы.
        ui.add(egui::Label::new(RichText::new(format!("«{note}»")).italics()).wrap());
    }
    ui.add_space(4.0);
    let plan = &offer.draft.plan;
    let has_doubts = plan.changes.iter().any(|change| !change.doubts.is_empty());
    if has_doubts {
        let text = language.pick(
            "Проверка нашла в правках сомнительное, замечания показаны рядом.",
            "The check has found doubtful changes, the remarks are shown next to them.",
        );
        let text = RichText::new(text).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
    }
    if plan.is_moved() {
        let text = language.pick(
            "Документ с тех пор изменился. Правки агента перенесены на новые места, адреса ниже прежние.",
            "The document has changed since then. The agent's changes moved to their new places, the addresses below are the old ones.",
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(language.pick("Применить", "Apply")).clicked() {
            output.push(Verdict::Accept.into());
        }
        if ui.button(language.pick("Отклонить", "Reject")).clicked() {
            output.push(Verdict::Refuse.into());
        }
    });
    let count = plan.changes.len();
    ui.weak(tr!(
        language,
        "Изменений: {count}. Они применяются вместе и отменяются одним шагом.",
        "Changes: {count}. They are applied together and undone in one step."
    ));
    ui.add_space(8.0);
    for (index, change) in plan.changes.iter().take(MAX_CHANGES).enumerate() {
        ui.push_id(index, |ui| one(ui, kit, change));
        ui.add_space(6.0);
    }
    if let Some(rest) = count.checked_sub(MAX_CHANGES).filter(|rest| *rest > 0) {
        let text = tr!(
            language,
            "Ещё {rest} правок здесь не поместились.",
            "{rest} more changes are not shown here."
        );
        ui.add(egui::Label::new(RichText::new(text).color(kit.colors.warning)).wrap());
    }
    crate::assistant::consequences(ui, kit, &plan.consequences);
    ui.add_space(12.0);
}

fn one(ui: &mut Ui, kit: &Kit, change: &Change) {
    ui.weak(place(&change.at, kit.language));
    let headings = [
        kit.language.pick("До правки", "Original"),
        kit.language.pick("После правки", "Proposed"),
    ];
    crate::difference::show(ui, kit, headings, &change.before, &change.after);
    for doubt in &change.doubts {
        let text = RichText::new(sentence(doubt)).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
    }
}

/// Новые абзацы и фигуры предложения получают номера из далёкого промежутка.
/// Человеку такой номер ничего не говорит.
fn place(at: &str, language: Language) -> &str {
    const DRAFTS: u64 = 1 << 30;
    let mut numbers = at.split(|symbol: char| !symbol.is_ascii_digit());
    match numbers.any(|number| number.parse().is_ok_and(|number: u64| number >= DRAFTS)) {
        true => language.pick("Новое место", "New place"),
        false => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_numbers_are_not_shown_to_a_person() {
        let shown = |at| place(at, Language::Russian);
        assert_eq!(shown("p2130706433"), "Новое место");
        assert_eq!(shown("s2130706433/o3"), "Новое место");
        for at in ["p12", "Лист1!A1048576", "s256/title", "20261223!B2"] {
            assert_eq!(shown(at), at);
        }
    }
}
