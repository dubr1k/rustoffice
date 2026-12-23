//! Текст сноски у курсора или новой сноски.

use egui::{Label, RichText, TextEdit, Ui};
use ro_i18n::Localize;
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_view_kit::Kit;
use ro_writer::{Note, NoteEdit, NoteKind, Selection, WriterSession};

use crate::inspector::heading;
use crate::request::Request;

type Key = (DocumentId, Revision, Selection);

#[derive(Default)]
pub struct Editor {
    key: Option<Key>,
    text: String,
    /// Текст в поле до правки.
    before: String,
    /// Вид сноски, которую вставят после ввода текста.
    adding: Option<NoteKind>,
    wants_focus: bool,
}

impl Editor {
    /// Открывает поле: для новой сноски или для той, что стоит у курсора.
    pub fn open(&mut self, kind: Option<NoteKind>) {
        self.key = None;
        self.adding = kind;
        self.wants_focus = true;
    }

    /// Набран ли текст, который ещё не вошёл в документ.
    pub fn is_unfinished(&self, document: DocumentId) -> bool {
        self.key.is_some_and(|key| key.0 == document) && self.text.trim() != self.before.trim()
    }

    pub fn forget(&mut self, document: DocumentId) {
        if self.key.is_some_and(|key| key.0 == document) {
            *self = Self::default();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &WriterSession,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let document = session.model();
        let key = (session.id(), session.revision(), *session.selection());
        if self.key != Some(key) {
            // Команда уже сбросила ключ, движение курсора отменяет вставку.
            if self.key.is_some() {
                self.adding = None;
            }
            self.key = Some(key);
            self.text = match self.adding {
                Some(_) => String::new(),
                None => document
                    .note_at(session.selection())
                    .map(|note| note.text.clone())
                    .unwrap_or_default(),
            };
            self.before.clone_from(&self.text);
        }
        let known = match self.adding {
            Some(_) => None,
            None => document.note_at(session.selection()),
        };
        let Some(kind) = self.adding.or(known.map(|note| note.kind)) else {
            self.wants_focus = false;
            return;
        };
        let title = match kind {
            NoteKind::Footnote => language.pick("Сноска", "Footnote"),
            NoteKind::Endnote => language.pick("Концевая сноска", "Endnote"),
        };
        let label = known.and_then(|note| document.note_label(note.kind, &note.id));
        heading(
            ui,
            &label.map_or_else(|| title.to_owned(), |label| format!("{title} {label}")),
        );
        let is_protected = known.is_some_and(|note| note.is_protected);
        let field = TextEdit::multiline(&mut self.text)
            .desired_rows(3)
            .desired_width(f32::INFINITY);
        let field = ui.add_enabled(!is_protected, field);
        field.widget_info(|| {
            let name = language.pick("Текст сноски", "Note text");
            egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, !is_protected, name)
        });
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        if known.is_some_and(|note| note.citation.is_some()) {
            ui.weak(language.pick("Ссылка связана с карточкой. Измените её в разделе «Ссылки» → «Источники и цитаты».", "Edit the linked source under References → Sources and citations."));
        } else if is_protected {
            let text = ro_writer::EditError::ComplexNote.localize(language);
            ui.add(Label::new(RichText::new(text).weak()).wrap());
        }
        let clean = Note::clean(&self.text).ok();
        let is_changed = clean.as_deref() != known.map(|note| note.text.as_str());
        ui.horizontal(|ui| {
            let name = match known {
                Some(_) => language.pick("Применить", "Apply"),
                None => language.pick("Вставить", "Insert"),
            };
            let is_ready = !is_protected && is_changed && clean.is_some();
            if ui.add_enabled(is_ready, egui::Button::new(name)).clicked()
                && let Some(text) = clean
            {
                let edit = match self.adding.take() {
                    Some(kind) => NoteEdit::Insert(kind, text),
                    None => NoteEdit::SetText(text),
                };
                output.push(Request::Commit(Action::Note(edit)));
            }
            if known.is_some() {
                if ui.button(language.pick("Удалить", "Delete")).clicked() {
                    output.push(Request::Commit(Action::Note(NoteEdit::Remove)));
                }
            } else if ui.button(language.pick("Отмена", "Cancel")).clicked() {
                self.adding = None;
                self.text.clear();
            }
        });
    }
}
