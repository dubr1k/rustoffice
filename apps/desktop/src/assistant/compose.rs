//! Вопрос: готовое или своё задание и фрагмент, который увидит модель.

use egui::{CollapsingHeader, Key, RichText, TextEdit, Ui};
use ro_ai_context::{Chosen, tasks};
use ro_documents::DocumentKind;
use ro_i18n::{Language, Localize, plural, tr};
use ro_view_kit::Kit;

use super::{Connection, Preview, Step, Talk};
use crate::dialogs::sentence;
use crate::request::Request;

/// О чём спрашивают в PDF: о видимой странице или обо всём файле.
pub(super) struct Reach<'a> {
    pub wants_all: &'a mut bool,
    pub chosen: Option<&'a Chosen>,
}

impl Reach<'_> {
    pub fn show(&mut self, ui: &mut Ui, language: Language, selected: bool) {
        let local = if selected {
            language.pick("Выделенное", "Selection")
        } else {
            language.pick("Текущая страница", "Current page")
        };
        ui.horizontal_wrapped(|ui| {
            for (is_all, name) in [
                (false, local),
                (true, language.pick("Весь документ", "Whole document")),
            ] {
                ui.selectable_value(self.wants_all, is_all, name);
            }
        });
        if *self.wants_all {
            let text = match self.chosen {
                None => language
                    .pick("Читаю страницы…", "Reading the pages…")
                    .to_owned(),
                Some(chosen) if chosen.is_whole() => language
                    .pick(
                        "Модель увидит все страницы с текстом.",
                        "The model will see every page with text.",
                    )
                    .to_owned(),
                Some(chosen) => {
                    let (pages, total) = (spans(&chosen.pages), chosen.total);
                    tr!(
                        language,
                        "Документ целиком не помещается. По словам вопроса выбраны страницы {pages} из {total}.",
                        "The whole document does not fit. Pages {pages} of {total} were chosen by the words of the question."
                    )
                }
            };
            ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
        }
        ui.add_space(4.0);
    }
}

/// Номера страниц, соседние — через тире.
fn spans(pages: &[usize]) -> String {
    let groups = pages.chunk_by(|a, b| a + 1 == *b);
    let groups = groups.map(|group| match group {
        [first, .., last] => format!("{first}–{last}"),
        _ => group.iter().map(usize::to_string).collect(),
    });
    groups.collect::<Vec<_>>().join(", ")
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    kind: DocumentKind,
    talk: &mut Talk,
    preview: Option<&Preview>,
    connection: &Connection,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let Some(preview) = preview else { return };
    let context = match &preview.context {
        Ok(context) => context,
        Err(reason) => {
            let text = sentence(&reason.localize(language));
            ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
            return;
        }
    };
    let instruction = &mut talk.instruction;
    let reading = &mut talk.reading;
    let before = talk
        .wants_all
        .then(|| reading.query(instruction).to_owned());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for task in tasks(kind) {
            let text = task.instruction.get(language);
            let is_on = !reading.active() && instruction == text;
            let button = ui.add(egui::Button::new(task.title.get(language)).selected(is_on));
            if button.on_hover_text(text).clicked() {
                reading.close();
                text.clone_into(instruction);
            }
        }
        if kind == DocumentKind::Pdf {
            reading.buttons(ui, language);
        }
    });
    ui.add_space(4.0);
    let (mut is_ready, by_key) = if kind == DocumentKind::Pdf && reading.active() {
        (reading.configure(ui, language), false)
    } else {
        let label = ui.label(language.pick("Задание", "Instruction"));
        let field = TextEdit::multiline(instruction)
            .hint_text(language.pick(
                "Что сделать с выделенным фрагментом",
                "What to do with the selected fragment",
            ))
            .desired_rows(3)
            .desired_width(f32::INFINITY);
        let field = ui.add(field).labelled_by(label.id);
        let shortcut = field.has_focus()
            && ui.input(|input| input.modifiers.command && input.key_pressed(Key::Enter));
        (!instruction.trim().is_empty(), shortcut)
    };
    if before.is_some_and(|previous| previous != reading.query(instruction)) {
        // Отбор страниц для большого PDF зависит от темы и обновится в следующем кадре.
        ui.ctx().request_repaint();
        is_ready = false;
    }
    let send = match connection.is_external {
        true => {
            let host = host(&connection.address);
            tr!(language, "Отправить на {host}", "Send to {host}")
        }
        false => language.pick("Спросить", "Ask").to_owned(),
    };
    let is_sent = ui.add_enabled(is_ready, egui::Button::new(send)).clicked();
    // Внешней службе фрагмент уходит только по кнопке с её адресом.
    if is_sent || (by_key && is_ready && !connection.is_external) {
        output.push(Step::Ask.into());
    }
    ui.add_space(6.0);
    let size = count(context.size(), language);
    let title = tr!(
        language,
        "Увидит модель: {size}",
        "The model will see: {size}"
    );
    CollapsingHeader::new(title)
        .id_salt("assistant fragment")
        .default_open(true)
        .show(ui, |ui| {
            let text = preview.text.trim_end();
            ui.add(egui::Label::new(text).wrap().selectable(true));
        });
    if context.hidden > 0 {
        let hidden = context.hidden;
        let text = tr!(
            language,
            "Ячейки скрытых строк и столбцов не передаются: {hidden}.",
            "Cells in hidden rows and columns are not sent: {hidden}."
        );
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    }
}

pub(super) fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

fn count(size: usize, language: Language) -> String {
    let word = plural(
        language,
        size as u64,
        ["знак", "знака", "знаков"],
        ["character", "characters"],
    );
    format!("{size} {word}")
}
