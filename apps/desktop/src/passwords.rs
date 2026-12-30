//! Пароль на открытие: вопрос при открытии и защита документа.

use std::path::PathBuf;

use egui::{Context, Id, RichText, Ui};
use ro_documents::Password;
use ro_i18n::Language;
use ro_shell::{Refusal, TabId};
use ro_storage::Draft;
use ro_view_kit::Kit;

use crate::app::App;
use crate::dialogs::Question;

/// Сколько паролей помнит окно, пока оно открыто. На диск они не пишутся.
const REMEMBERED: usize = 32;

/// Что не открылось без пароля.
#[derive(Debug, Clone, PartialEq)]
pub enum Closed {
    File(PathBuf),
    Draft(Box<Draft>),
}

/// Набранное в вопросе.
#[derive(Clone, Default)]
struct Typed {
    password: String,
    again: String,
}

/// Что вышло из полей: пароль, если его можно принять, и нажат ли Enter.
pub(crate) struct Entry {
    pub password: Option<String>,
    pub is_entered: bool,
}

fn place() -> Id {
    Id::unique("typed password")
}

/// Поля вопроса. Новый пароль набирают дважды: восстановить его нельзя.
pub(crate) fn fields(ui: &mut Ui, kit: &Kit, is_new: bool) -> Entry {
    let language = kit.language;
    let mut typed: Typed = ui.data(|data| data.get_temp(place())).unwrap_or_default();
    let is_first = ui.memory(|memory| memory.focused().is_none());
    let field = |ui: &mut Ui, text: &mut String, title: &str| {
        let label = ui.label(title);
        let edit = ro_view_kit::singleline(text)
            .password(true)
            .char_limit(Password::MAX)
            .desired_width(f32::INFINITY);
        ui.add(edit).labelled_by(label.id)
    };
    let title = language.pick("Пароль", "Password");
    let first = field(ui, &mut typed.password, title);
    if is_first {
        first.request_focus();
    }
    let mut last = first;
    if is_new {
        ui.add_space(4.0);
        let title = language.pick("Ещё раз", "Again");
        last = field(ui, &mut typed.again, title);
        if !typed.again.is_empty() && typed.again != typed.password {
            let text = language.pick("Пароли не совпадают", "The passwords differ");
            ui.label(RichText::new(text).color(kit.colors.error));
        }
    }
    let is_entered = last.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let is_ready = !typed.password.is_empty() && (!is_new || typed.again == typed.password);
    let password = is_ready.then(|| typed.password.clone());
    ui.data_mut(|data| data.insert_temp(place(), typed));
    Entry {
        password,
        is_entered,
    }
}

/// Стирает набранное, когда вопрос закрыт.
pub(crate) fn forget(ctx: &Context) {
    ctx.data_mut(|data| data.remove_temp::<Typed>(place()));
}

/// Подсказка под заголовком вопроса о новом пароле.
pub(crate) fn warning(language: Language) -> &'static str {
    language.pick(
        "Файл будет зашифрован, когда вы его сохраните. Забытый пароль восстановить нельзя, документ без него не открыть. Прежние версии в истории останутся без пароля.",
        "The file will be encrypted when you save it. A forgotten password cannot be recovered and the document cannot be opened without it. Earlier versions in the history stay without a password.",
    )
}

impl App {
    fn keep_password(&mut self, password: Password) {
        self.passwords.retain(|known| *known != password);
        self.passwords.push(password);
        if self.passwords.len() > REMEMBERED {
            self.passwords.remove(0);
        }
    }

    /// Файл не открылся. Если дело в пароле, спрашивает его.
    pub(crate) fn refused(&mut self, ctx: &Context, closed: Closed, refusal: Refusal) {
        let is_wrong = self.unlocking.take().as_ref() == Some(&closed);
        if is_wrong && refusal.is_locked {
            // Последним добавлен пароль, который только что не подошёл.
            self.passwords.pop();
        }
        // Другой вопрос ещё ждёт ответа, перебивать его нельзя.
        if refusal.is_locked && self.question.is_none() {
            return self.ask(ctx, Question::Unlock { closed, is_wrong });
        }
        match closed {
            Closed::File(path) => self.not_opened(&path, &refusal.reason),
            Closed::Draft(draft) => self.complain(&format!("{} — {}", draft.title, refusal.reason)),
        }
    }

    /// Пробует открыть ещё раз с названным паролем.
    pub(crate) fn unlock(&mut self, closed: Closed, password: &str) {
        self.keep_password(Password::new(password));
        self.unlocking = Some(closed.clone());
        match closed {
            Closed::File(path) => self.queue.push_front(path),
            Closed::Draft(draft) => self.restore(*draft),
        }
    }

    /// Ставит пароль документу или снимает его.
    pub(crate) fn protect(&mut self, ctx: &Context, id: TabId, password: Option<&str>) {
        let password = password.map(Password::new);
        if let Some(password) = &password {
            self.keep_password(password.clone());
        }
        let language = self.window.language;
        let is_set = password.is_some();
        if let Some(tab) = self.window.tab_mut(id) {
            tab.document.set_password(password);
        }
        let text = match is_set {
            true => language.pick(
                "Пароль начнёт действовать после сохранения.",
                "The password takes effect after saving.",
            ),
            false => language.pick(
                "Файл станет открытым после сохранения.",
                "The file becomes unprotected after saving.",
            ),
        };
        self.say(ctx, text.to_owned());
    }
}
