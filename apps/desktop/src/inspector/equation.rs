//! Формула у курсора и новая формула.

mod fresh;

use std::collections::HashMap;

use egui::{FontId, Label, RichText, TextEdit, Ui};
use ro_i18n::Localize;
use ro_session::DocumentId;
use ro_shell::Action;
use ro_view_kit::Kit;
use ro_writer::{Equation, EquationPlace, WriterSession};

use self::fresh::Fresh;
use super::heading;
use crate::request::Request;

type Key = (DocumentId, EquationPlace);

/// Запись формулы, которую ещё не перенесли в документ.
struct Draft {
    /// Запись в документе, с которой начали правку.
    known: String,
    text: String,
}

impl Draft {
    fn new(label: &str) -> Self {
        Self {
            known: label.to_owned(),
            text: label.to_owned(),
        }
    }

    fn is_changed(&self) -> bool {
        self.text.trim() != self.known
    }

    /// Стоит ли на этом месте та же формула, с которой начали правку.
    fn is_for(&self, session: &WriterSession, place: EquationPlace) -> bool {
        let mut equations = session.model().equations(place.paragraph);
        equations.any(|(known, object)| known == place && object.label == self.known)
    }
}

/// Недописанная формула дожидается возвращения к ней, в том числе с другой
/// вкладки.
#[derive(Default)]
pub struct Editor {
    current: Option<Key>,
    drafts: HashMap<Key, Draft>,
    /// Формулы, которые ещё не вставили. Ждут возвращения на свою вкладку.
    fresh: HashMap<DocumentId, Fresh>,
}

impl Editor {
    /// Открывает поле новой формулы.
    pub fn open(&mut self, document: DocumentId) {
        self.fresh.entry(document).or_default().focus();
    }

    pub fn is_unfinished(&self, session: &WriterSession) -> bool {
        let mut fresh = self.fresh.get(&session.id()).into_iter();
        if fresh.any(|fresh| !fresh.is_empty()) {
            return true;
        }
        let mut drafts = self.drafts.iter();
        drafts.any(|((id, place), draft)| {
            *id == session.id() && draft.is_changed() && draft.is_for(session, *place)
        })
    }

    pub fn forget(&mut self, document: DocumentId) {
        self.drafts.retain(|(id, _), _| *id != document);
        self.fresh.remove(&document);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &WriterSession,
        editable: bool,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let found = session.model().equation_at(session.selection());
        let key = found.map(|(place, _)| (session.id(), place));
        if self.current != key
            && let Some(last) = std::mem::replace(&mut self.current, key)
        {
            self.leave(last, session, output);
        }
        if editable && let Some(fresh) = self.fresh.get_mut(&session.id()) {
            if fresh.show(ui, kit, output) {
                self.fresh.remove(&session.id());
            }
            return;
        }
        let Some((place, object)) = found else {
            return;
        };
        heading(ui, language.pick("Формула", "Equation"));
        if object.equation.is_none() || !editable {
            ui.add(Label::new(&object.label).wrap());
            let reason = language.pick(
                "В этой формуле есть элементы или оформление, которые RustOffice не умеет записывать. В файле она сохранится.",
                "This equation has elements or formatting that RustOffice cannot write. The file keeps it.",
            );
            if object.equation.is_none() {
                ui.add(Label::new(RichText::new(reason).weak()).wrap());
            }
            return;
        }
        let key = (session.id(), place);
        // Отмена, повтор и чужая правка меняют запись без участия поля.
        let draft = self.drafts.entry(key);
        let draft = draft.or_insert_with(|| Draft::new(&object.label));
        if draft.known != object.label {
            *draft = Draft::new(&object.label);
        }
        let label =
            ui.label(RichText::new(language.pick("Запись как в LaTeX", "LaTeX notation")).weak());
        let field = TextEdit::multiline(&mut draft.text)
            .font(FontId::monospace(13.0))
            .desired_width(f32::INFINITY)
            .desired_rows(2);
        let field = ui.add(field).labelled_by(label.id);
        field.clone().on_hover_text(language.pick(
            r"Дробь \frac{a}{b}, индексы x_1 и x^2, корень \sqrt{x}, сумма \sum_{i=1}^n{a_i}, слова \text{…}",
            r"Fraction \frac{a}{b}, indices x_1 and x^2, root \sqrt{x}, sum \sum_{i=1}^n{a_i}, words \text{…}",
        ));
        let is_changed = draft.is_changed();
        let parsed = Equation::parse(&draft.text);
        if let Err(error) = &parsed
            && is_changed
        {
            let text = RichText::new(error.localize(language)).color(kit.colors.warning);
            ui.add(Label::new(text).wrap());
        }
        let is_ready = is_changed && parsed.is_ok();
        let button = egui::Button::new(language.pick("Заменить формулу", "Replace equation"));
        let is_pressed = ui.add_enabled(is_ready, button).clicked();
        if is_ready && (is_pressed || field.lost_focus()) {
            output.push(Request::Commit(Action::Equation(place, draft.text.clone())));
            // Документ вернёт свою запись той же формулы.
            self.drafts.remove(&key);
        }
    }

    /// Курсор ушёл от формулы раньше, чем поле сообщило о потере фокуса.
    /// Готовая запись переносится в документ, недописанная остаётся в запасе.
    fn leave(&mut self, key: Key, session: &WriterSession, output: &mut Vec<Request>) {
        let (id, place) = key;
        if id != session.id() {
            return;
        }
        let Some(draft) = self.drafts.remove(&key) else {
            return;
        };
        if !draft.is_for(session, place) || !draft.is_changed() {
            return;
        }
        match Equation::parse(&draft.text) {
            Ok(_) => output.push(Request::Commit(Action::Equation(place, draft.text))),
            Err(_) => {
                self.drafts.insert(key, draft);
            }
        }
    }
}
