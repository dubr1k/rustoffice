//! Показ предложения: что было, что станет и что изменится следом.

use egui::{RichText, Ui};
use ro_ai_proposals::{Mention, Proposal, Suggestion};
use ro_commands::{Change, Edit};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, tr};
use ro_view_kit::Kit;

use super::Step;
use crate::dialogs::sentence;
use crate::request::Request;

/// Больше строк последствий никто не прочитает, остальные показывает счётчик.
const MAX_CONSEQUENCES: usize = 12;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    proposal: &mut Proposal,
    document: &OpenDocument,
    is_updated: bool,
    recipient: Option<&str>,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    answer(ui, kit, proposal, output);
    if proposal.suggestions.is_empty() {
        if proposal.answer.is_empty() {
            ui.label(language.pick(
                "Модель не предложила изменений.",
                "The model suggested no changes.",
            ));
        }
        if ui
            .button(language.pick("Новый вопрос", "New question"))
            .clicked()
        {
            output.push(Step::Refuse.into());
        }
        return;
    }
    let is_current = proposal.context.is_current(document);
    let warning = match (is_current, is_updated) {
        (false, _) => Some(language.pick(
            "Документ изменился с момента запроса. Проверьте предложение заново.",
            "The document has changed since your request. Check the suggestion again.",
        )),
        (true, true) => Some(language.pick(
            "Результат изменился вместе с документом. Посмотрите его ещё раз.",
            "The result has changed with the document. Review it once more.",
        )),
        _ => None,
    };
    if let Some(text) = warning {
        let text = RichText::new(text).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
        ui.add_space(4.0);
    }
    let is_doubted = proposal.suggestions.iter().any(Suggestion::has_doubts);
    if is_doubted {
        let text = language.pick(
            "Правки с замечаниями проверки не отмечены. Посмотрите их сами или попросите модель исправить.",
            "Changes with remarks from the check are not ticked. Look at them or ask the model to correct them.",
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        ui.add_space(4.0);
    }
    buttons(ui, language, proposal, is_current, output);
    if is_doubted && is_current {
        let name = match recipient {
            Some(host) => tr!(
                language,
                "Отправить замечания на {host}",
                "Send the remarks to {host}"
            ),
            None => language
                .pick("Попросить исправить", "Ask to correct")
                .to_owned(),
        };
        if ui.button(name).clicked() {
            output.push(Step::Repair.into());
        }
    }
    ui.add_space(8.0);
    let kind = proposal.context.kind;
    let mut is_changed = false;
    for (index, suggestion) in proposal.suggestions.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            is_changed |= one(ui, kit, kind, suggestion, output);
        });
        ui.add_space(6.0);
    }
    if is_changed {
        // От набора правок зависят последствия.
        output.push(Step::Check.into());
    }
    consequences(ui, kit, &proposal.consequences);
}

/// Ответ модели. Адреса из фрагмента ведут к своим местам в документе.
fn answer(ui: &mut Ui, kit: &Kit, proposal: &Proposal, output: &mut Vec<Request>) {
    let language = kit.language;
    if proposal.answer.is_empty() {
        return;
    }
    for line in &proposal.cited.lines {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for piece in line {
                match piece {
                    Mention::Text(text) => {
                        ui.add(egui::Label::new(text).wrap().selectable(true));
                    }
                    Mention::Place { at, label } => {
                        if ui.link(label).on_hover_text(at).clicked() {
                            output.push(Step::Show(at.clone()).into());
                        }
                    }
                }
            }
        });
    }
    let unknown = &proposal.cited.unknown;
    let is_answer = proposal.suggestions.is_empty();
    let note = if !unknown.is_empty() {
        let places = unknown.join(", ");
        Some(tr!(
            language,
            "Таких мест во фрагменте нет: {places}. Проверьте ответ.",
            "The fragment has no such places: {places}. Check the answer."
        ))
    } else if is_answer
        && proposal.context.kind == DocumentKind::Pdf
        && !proposal.cited.has_places()
    {
        let text = language.pick(
            "Модель не указала страницы. Проверьте ответ по документу.",
            "The model named no pages. Check the answer against the document.",
        );
        Some(text.to_owned())
    } else {
        None
    };
    if let Some(text) = note {
        let text = RichText::new(text).color(kit.colors.warning);
        ui.add(egui::Label::new(text).wrap());
    }
    ui.add_space(8.0);
}

fn buttons(
    ui: &mut Ui,
    language: Language,
    proposal: &Proposal,
    is_current: bool,
    output: &mut Vec<Request>,
) {
    let all = proposal.suggestions.len();
    let chosen = proposal.suggestions.iter();
    let chosen = chosen.filter(|known| known.is_accepted).count();
    ui.horizontal_wrapped(|ui| {
        if is_current {
            let name = match all == chosen {
                true => language.pick("Применить", "Apply").to_owned(),
                false => tr!(
                    language,
                    "Применить {chosen} из {all}",
                    "Apply {chosen} of {all}"
                ),
            };
            let accept = egui::Button::new(name);
            if ui.add_enabled(chosen > 0, accept).clicked() {
                output.push(Step::Accept.into());
            }
        } else {
            let name = language.pick("Проверить заново", "Check again");
            if ui.button(name).clicked() {
                output.push(Step::Check.into());
            }
        }
        if ui.button(language.pick("Отклонить", "Reject")).clicked() {
            output.push(Step::Refuse.into());
        }
    });
}

/// Одна правка. Возвращает `true`, если её включили или выключили.
fn one(
    ui: &mut Ui,
    kit: &Kit,
    kind: DocumentKind,
    suggestion: &mut Suggestion,
    output: &mut Vec<Request>,
) -> bool {
    let title = title(kind, suggestion, kit.language);
    let is_changed = ui
        .horizontal_wrapped(|ui| {
            let is_changed = ui.checkbox(&mut suggestion.is_accepted, title).changed();
            // У нового слайда или абзаца места в документе ещё нет.
            let is_new = matches!(
                suggestion.edit,
                Edit::InsertAfter { .. } | Edit::AddSlide { .. }
            );
            if let Some(change) = suggestion.changes.first()
                && !is_new
                && ui.link(kit.language.pick("Показать", "Show")).clicked()
            {
                output.push(Step::Show(change.at.clone()).into());
            }
            is_changed
        })
        .inner;
    for change in &suggestion.changes {
        if suggestion.changes.len() > 1 {
            ui.weak(&change.at);
        }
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
    is_changed
}

fn title(kind: DocumentKind, suggestion: &Suggestion, language: Language) -> String {
    let change = suggestion.changes.first();
    let at = change.map_or("", |change| change.at.as_str());
    let is_many = suggestion.changes.len() > 1;
    let plain = |russian: &str, english: &str| language.pick(russian, english).to_owned();
    match (kind, &suggestion.edit) {
        (DocumentKind::Sheets, _) if is_many => plain("Ячейки", "Cells"),
        (DocumentKind::Sheets, _) => tr!(language, "Ячейка {at}", "Cell {at}"),
        (DocumentKind::Writer, Edit::InsertAfter { .. }) => plain("Новый абзац", "New paragraph"),
        (DocumentKind::Writer, Edit::Delete { .. }) => plain("Удалить абзац", "Delete paragraph"),
        (DocumentKind::Writer, Edit::AddComment { .. }) => plain("Примечание", "Comment"),
        (DocumentKind::Writer, _) => plain("Изменить абзац", "Change paragraph"),
        (DocumentKind::Markdown | DocumentKind::Latex, Edit::InsertAfter { at, .. }) => {
            tr!(
                language,
                "Вставить после строки {at}",
                "Insert after line {at}"
            )
        }
        (DocumentKind::Markdown | DocumentKind::Latex, Edit::Delete { at }) => {
            tr!(language, "Удалить, строка {at}", "Delete, line {at}")
        }
        (DocumentKind::Markdown | DocumentKind::Latex, Edit::SetText { at, .. }) => {
            tr!(language, "Изменить, строка {at}", "Change, line {at}")
        }
        (DocumentKind::Slides, Edit::SetText { text, .. }) => {
            let count = ro_shell::word_count(ro_text::count_words(text), language);
            tr!(
                language,
                "Текст на слайде · {count}",
                "Slide text · {count}"
            )
        }
        (DocumentKind::Slides, Edit::AddSlide { .. }) => plain("Новый слайд", "New slide"),
        (DocumentKind::Slides, Edit::SetNotes { .. }) => {
            plain("Заметки докладчика", "Speaker notes")
        }
        (DocumentKind::Pdf, _) => plain("Распознанное слово", "Recognized word"),
        _ => at.to_owned(),
    }
}

pub(crate) fn consequences(ui: &mut Ui, kit: &Kit, changes: &[Change]) {
    if changes.is_empty() {
        return;
    }
    let language = kit.language;
    ui.separator();
    ui.label(RichText::new(language.pick("Изменится следом", "Will also change")).strong());
    for change in changes.iter().take(MAX_CONSEQUENCES) {
        let (at, before, after) = (&change.at, &change.before, &change.after);
        let text = format!("{at}: {before} → {after}");
        ui.add(egui::Label::new(text).wrap());
    }
    if let Some(rest) = changes.len().checked_sub(MAX_CONSEQUENCES)
        && rest > 0
    {
        ui.weak(tr!(language, "И ещё {rest}", "And {rest} more"));
    }
}
