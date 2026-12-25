//! Отметки предметного указателя: термин выделенного текста и список отметок
//! абзаца. Сами отметки в тексте не видны.

use crate::buttons::pill;
use egui::{Button, Ui};
use ro_session::{DocumentId, Revision};
use ro_shell::{Action, Command};
use ro_view_kit::Kit;
use ro_writer::{FieldEdit, IndexMark, Position, Selection, WriterSession};

use crate::inspector::heading;
use crate::request::Request;

/// Длиннее выделение термином не становится.
const LONGEST: usize = 100;

#[derive(Default)]
pub struct Editor {
    /// Команда открыла панель в этом документе.
    open: Option<DocumentId>,
    is_wanted: bool,
    key: Option<(DocumentId, Revision, Selection)>,
    marks: Vec<(Position, String)>,
    text: String,
}

impl Editor {
    pub fn open(&mut self) {
        self.is_wanted = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &WriterSession,
        output: &mut Vec<Request>,
    ) {
        let (language, document) = (kit.language, session.model());
        let was_wanted = std::mem::take(&mut self.is_wanted);
        if was_wanted {
            self.open = Some(session.id());
        }
        if self.open != Some(session.id()) || document.open_band().is_some() {
            return;
        }
        let selection = *session.selection();
        let key = (session.id(), session.revision(), selection);
        if self.key != Some(key) {
            let paragraph = document.paragraph(selection.head.paragraph);
            self.marks = paragraph
                .map(|own| document.index_marks(own))
                .unwrap_or_default();
            let selected = document.selected_text(&selection);
            let selected = selected.trim();
            if !selected.is_empty() && selected.chars().count() <= LONGEST {
                // Двоеточие в выделенном тексте уровней не разделяет.
                self.text = selected.replace('\n', " ").replace(':', "\\:");
            }
            self.key = Some(key);
        }
        heading(ui, language.pick("Предметный указатель", "Index"));
        let mut commit = |edit| output.push(Command::Edit(Action::Fields(edit)).into());
        let mut removed = None;
        for (at, text) in &self.marks {
            ui.horizontal_wrapped(|ui| {
                ui.label(text);
                let hint = language.pick("Снять отметку", "Remove entry");
                if ui.add(pill("✕")).on_hover_text(hint).clicked() {
                    removed = Some(*at);
                }
            });
        }
        if let Some(at) = removed {
            commit(FieldEdit::RemoveIndexMark(at));
        }
        let field = ro_view_kit::singleline(&mut self.text)
            .hint_text(language.pick("Термин:подчинённый", "Entry:subentry"))
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        field.widget_info(|| {
            let name = language.pick("Термин указателя", "Index entry");
            egui::WidgetInfo::labeled(egui::Role::TextInput, true, name)
        });
        if was_wanted {
            field.request_focus();
            field.scroll_to_me(None);
        }
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let is_ready = !self.text.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            let one = Button::new(language.pick("Отметить", "Mark"));
            let one = ui.add_enabled(is_ready, one).clicked() || (is_ready && entered);
            let all = Button::new(language.pick("Отметить все", "Mark all"));
            let hint = language.pick(
                "Первое вхождение в каждом абзаце",
                "The first occurrence in every paragraph",
            );
            let all = ui.add_enabled(is_ready, all).on_hover_text(hint).clicked();
            if one || all {
                commit(FieldEdit::IndexMark(IndexMark {
                    text: self.text.trim().to_owned(),
                    is_everywhere: all,
                }));
            }
            if ui.button(language.pick("Закрыть", "Close")).clicked() {
                self.open = None;
            }
        });
    }
}
