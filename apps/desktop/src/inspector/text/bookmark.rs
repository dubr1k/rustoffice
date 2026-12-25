//! Закладки документа: переход, новая и удаление.

use crate::buttons::pill;
use egui::{Button, Ui};
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_view_kit::Kit;
use ro_writer::{Bookmark, BookmarkEdit, WriterSession};

use crate::inspector::heading;
use crate::request::Request;

#[derive(Default)]
pub struct Editor {
    key: Option<(DocumentId, Revision)>,
    known: Vec<Bookmark>,
    name: String,
    /// Команда просит поставить курсор в поле.
    wants_focus: bool,
}

impl Editor {
    pub fn focus(&mut self) {
        self.wants_focus = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &WriterSession,
        output: &mut Vec<Request>,
    ) {
        let (language, document) = (kit.language, session.model());
        if document.open_band().is_some() {
            return;
        }
        let key = (session.id(), session.revision());
        if self.key != Some(key) {
            self.known = document.bookmarks();
            self.known.retain(|own| !own.is_hidden());
            self.key = Some(key);
        }
        if self.known.is_empty() && !self.wants_focus && self.name.is_empty() {
            return;
        }
        heading(ui, language.pick("Закладки", "Bookmarks"));
        let mut commit = |edit| output.push(Request::Commit(Action::Mark(edit)));
        for own in &self.known {
            ui.horizontal_wrapped(|ui| {
                if ui.link(&*own.name).clicked() {
                    commit(BookmarkEdit::Select(own.name.to_string()));
                }
                let remove = ui.add(pill("✕"));
                let hint = language.pick("Удалить закладку", "Remove bookmark");
                if remove.on_hover_text(hint).clicked() {
                    commit(BookmarkEdit::Remove(own.name.to_string()));
                }
            });
        }
        let field = ro_view_kit::singleline(&mut self.name)
            .hint_text(language.pick("Имя новой закладки", "New bookmark name"))
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        field.widget_info(|| {
            let name = language.pick("Имя закладки", "Bookmark name");
            egui::WidgetInfo::labeled(egui::Role::TextInput, true, name)
        });
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        let is_ready = Bookmark::check_name(self.name.trim()).is_ok();
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let button = Button::new(language.pick("Отметить выделенное", "Mark the selection"));
        let clicked = ui.add_enabled(is_ready, button).clicked();
        if clicked || (is_ready && entered) {
            let name = std::mem::take(&mut self.name);
            commit(BookmarkEdit::Set(name.trim().to_owned()));
        }
    }
}
