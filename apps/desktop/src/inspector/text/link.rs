//! Адрес ссылки у курсора или нового выделения.

use egui::{Label, RichText, Ui};
use ro_i18n::Localize;
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_view_kit::{Icon, Kit, illustrated};
use ro_writer::{Link, Selection, WriterSession};

use crate::inspector::heading;
use crate::request::Request;

type Key = (DocumentId, Revision, Selection);

#[derive(Default)]
pub struct Editor {
    key: Option<Key>,
    known: String,
    text: String,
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
        let language = kit.language;
        let key = (session.id(), session.revision(), *session.selection());
        if self.key != Some(key) {
            let found = session.model().link_at(session.selection());
            self.known = found.map(|(_, _, link)| link.target).unwrap_or_default();
            self.text.clone_from(&self.known);
            self.key = Some(key);
        }
        heading(ui, language.pick("Ссылка", "Link"));
        let field = ro_view_kit::singleline(&mut self.text)
            .hint_text("https://")
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        field.widget_info(|| {
            let name = language.pick("Адрес ссылки", "Link address");
            egui::WidgetInfo::labeled(egui::Role::TextInput, true, name)
        });
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        let is_changed = self.text.trim() != self.known;
        let checked = Link::new(&self.text);
        if let Err(error) = &checked
            && is_changed
            && !self.text.trim().is_empty()
        {
            let text = RichText::new(error.localize(language)).color(kit.colors.warning);
            ui.add(Label::new(text).wrap());
        }
        let is_ready = is_changed && checked.is_ok();
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        ui.horizontal_wrapped(|ui| {
            let apply = illustrated(Icon::Link, language.pick("Применить", "Apply"));
            if ui.add_enabled(is_ready, apply).clicked() || (is_ready && entered) {
                let target = self.text.trim().to_owned();
                output.push(Request::Commit(Action::Link(Some(target))));
            }
            let remove = illustrated(Icon::Close, language.pick("Убрать ссылку", "Remove link"));
            if ui.add_enabled(!self.known.is_empty(), remove).clicked() {
                output.push(Request::Commit(Action::Link(None)));
            }
        });
    }
}
