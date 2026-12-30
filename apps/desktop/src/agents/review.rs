//! Раздел агента в панели помощника: доступ к вкладке и предложенные правки.

use egui::{RichText, ScrollArea, Ui};
use ro_commands::Change;
use ro_i18n::{Language, tr};
use ro_shell::{Command, Tab};
use ro_view_kit::Kit;

use super::{Agents, Offer, Verdict};
use crate::dialogs::sentence;
use crate::request::Request;

/// Не строим разметку всего предложения за один кадр.
const PAGE: usize = 20;

/// Чат и проверка правок занимают панель целиком, без формы локальной модели.
pub(crate) fn show(
    ui: &mut Ui,
    kit: &Kit,
    agents: &mut Agents,
    current: &Tab,
    view: Option<&crate::views::View>,
    output: &mut Vec<Request>,
    selected: &mut Option<String>,
    folder: Option<&std::path::Path>,
) -> bool {
    let tab = current.id();
    let language = kit.language;
    if agents.shows_chat(tab) {
        use super::chooser::Action;
        let action = agents.chooser.show(
            ui,
            kit,
            selected,
            super::run::Connection::new(folder, tab.value()),
            agents.activity.entry(tab).or_default(),
            agents.open.contains(&tab),
            current,
            view,
        );
        match action {
            Some(Action::Launch(agent)) => output.push(Request::LaunchAgent(tab, Box::new(agent))),
            Some(Action::Presentation(task)) => output.push(Request::NewPresentation(tab, task)),
            Some(Action::Stop) => output.push(Request::StopAgent(tab)),
            Some(Action::Share) => output.push(Command::ShareWithAgents.into()),
            Some(Action::Close) => output.push(Command::Toggle(ro_shell::Panel::Assistant).into()),
            None => {}
        }
        return true;
    }
    ui.add_space(8.0);
    let offer = agents.offer(tab).is_some();
    let is_open = agents.is_open(tab);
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
    if is_open {
        ui.horizontal_wrapped(|ui| {
            ui.strong(language.pick("Доступ открыт", "Tab shared")).on_hover_text(language.pick(
                "Клиенты CLI и MCP видят несохранённые правки. Закрытие доступа остановит чат, очистит его историю и отклонит ожидающие правки.",
                "CLI and MCP clients see unsaved changes. Revoking access stops the chat, clears its history and rejects pending edits.",
            ));
            if ui.button(language.pick("Закрыть доступ", "Revoke access")).clicked() {
                output.push(Command::ShareWithAgents.into());
            }
        });
    }
    if let Some(activity) = agents.activity.get(&tab) {
        activity.show(ui, language);
    }
    ui.separator();
    let Some(offer) = agents.offers.get_mut(&tab) else {
        return false;
    };
    ScrollArea::vertical()
        .id_salt(("agent offer", tab, offer.mark, offer.page))
        .auto_shrink([false, false])
        .show(ui, |ui| review(ui, kit, offer, output));
    true
}

mod visual;
pub(super) use visual::Preview;

fn review(ui: &mut Ui, kit: &Kit, offer: &mut Offer, output: &mut Vec<Request>) {
    let language = kit.language;
    let title = language.pick("Проверка правок агента", "Review agent edits");
    ui.label(RichText::new(title).strong());
    ui.weak(language.pick("Пока ничего не изменено.", "No edits applied yet."));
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
        let text = RichText::new(text).color(ui.visuals().warn_fg_color);
        ui.add(egui::Label::new(text).wrap());
    }
    if plan.is_moved() {
        let text = language.pick(
            "Документ с тех пор изменился. Правки агента перенесены на новые места, адреса ниже прежние.",
            "The document has changed since then. The agent's changes moved to their new places, the addresses below are the old ones.",
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    }
    if let Some(visual) = &offer.draft.visual {
        match visual {
            Ok(slides) => offer.preview.show(ui, language, slides),
            Err(()) => visual::unavailable(ui, language),
        }
    }
    let count = plan.changes.len();
    let range = change_page(ui, language, count, &mut offer.page);
    for index in range {
        ui.separator();
        ui.push_id(index, |ui| one(ui, kit, &plan.changes[index]));
        ui.add_space(6.0);
    }
    crate::assistant::consequences(ui, kit, &plan.consequences);
    ui.separator();
    ui.weak(tr!(
        language,
        "Всего изменений — {count}. Их можно отменить одним шагом.",
        "Total changes — {count}. Undo them in one step."
    ));
    let comment_id = ui.make_persistent_id(("revision comment", offer.mark));
    if let Some(comment) = &mut offer.comment {
        ui.strong(language.pick("Что исправить?", "What should change?"));
        let field = ui.add(
            egui::TextEdit::multiline(comment)
                .id(comment_id)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .char_limit(4000)
                .hint_text(language.pick("Комментарий агенту", "Feedback for the agent")),
        );
        ui.weak(language.pick(
            "Вариант будет отклонён. Проверьте сообщение в чате перед отправкой.",
            "This proposal will be rejected. Review the message in chat before sending.",
        ));
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !comment.trim().is_empty(),
                    egui::Button::new(language.pick("Вернуть в чат", "Return to chat")),
                )
                .clicked()
            {
                output.push(Verdict::Revise.into());
            }
            cancel = ui.button(language.pick("Отмена", "Cancel")).clicked();
        });
        if field.gained_focus() {
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
        if cancel {
            offer.comment = None;
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let apply = if count > 1 {
            language.pick("Принять все", "Accept all")
        } else {
            language.pick("Принять", "Accept")
        };
        let button = egui::Button::new(
            RichText::new(apply)
                .strong()
                .color(ui.visuals().hyperlink_color),
        )
        .fill(ui.visuals().selection.bg_fill);
        if ui.add(button).clicked() {
            output.push(Verdict::Accept.into());
        }
        if ui.button(language.pick("Отклонить", "Reject")).clicked() {
            output.push(Verdict::Refuse.into());
        }
        if ui
            .button(language.pick("На доработку", "Request changes"))
            .clicked()
        {
            offer.comment = Some(String::new());
            ui.memory_mut(|m| m.request_focus(comment_id));
        }
    });
    ui.add_space(12.0);
}

fn change_page(ui: &mut Ui, l: Language, count: usize, page: &mut usize) -> std::ops::Range<usize> {
    let last = count.saturating_sub(1) / PAGE;
    *page = (*page).min(last);
    if last > 0 {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(*page > 0, egui::Button::new(l.pick("Назад", "Back")))
                .clicked()
            {
                *page -= 1;
            }
            let start = *page * PAGE + 1;
            let end = (start + PAGE - 1).min(count);
            ui.label(tr!(
                l,
                "{start}–{end} из {count}",
                "{start}–{end} of {count}"
            ));
            if ui
                .add_enabled(*page < last, egui::Button::new(l.pick("Далее", "Next")))
                .clicked()
            {
                *page += 1;
            }
        });
    }
    let start = *page * PAGE;
    start..(start + PAGE).min(count)
}

fn one(ui: &mut Ui, kit: &Kit, change: &Change) {
    ui.weak(place(&change.at, kit.language));
    let headings = [
        kit.language.pick("Было", "Before"),
        kit.language.pick("Станет", "Proposed"),
    ];
    crate::difference::show(ui, kit, headings, &change.before, &change.after);
    for doubt in &change.doubts {
        let text = RichText::new(sentence(doubt)).color(ui.visuals().warn_fg_color);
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
    fn large_proposals_reach_the_last_edit_and_allow_going_back() {
        let mut stage = ro_stage::Stage::new(340., 300.);
        let mut page = 0;
        let mut visible = 0..0;
        for i in 0..=10 {
            let click = if i == 0 {
                Vec::new()
            } else {
                let at = stage.find("Далее").unwrap().center();
                ro_stage::click(at.x, at.y)
            };
            for events in [click, Vec::new(), Vec::new()] {
                stage.frame(events, |ui| {
                    visible = change_page(ui, Language::Russian, 201, &mut page);
                });
            }
            assert_eq!(visible, i * PAGE..((i + 1) * PAGE).min(201));
        }
        let at = stage.find("Назад").unwrap().center();
        stage.frame(ro_stage::click(at.x, at.y), |ui| {
            visible = change_page(ui, Language::Russian, 201, &mut page);
        });
        assert_eq!(visible, 180..200);
    }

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
