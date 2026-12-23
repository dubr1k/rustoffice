//! Ограничение правки документа Writer: вид, пароль, снятие.

use egui::{ComboBox, RichText, Ui};
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_shell::Action;
use ro_view_kit::Kit;
use ro_writer::{ProtectionMode, WriterSession};

use crate::inspector::heading;
use crate::request::Request;

pub struct Editor {
    document: Option<DocumentId>,
    mode: ProtectionMode,
    password: String,
    /// Раздел открыла команда.
    is_open: bool,
    wants_focus: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            document: None,
            mode: ProtectionMode::ReadOnly,
            password: String::new(),
            is_open: false,
            wants_focus: false,
        }
    }
}

impl Editor {
    pub fn open(&mut self) {
        self.is_open = true;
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
        // Пароль одного документа не должен попасть в другой.
        if self.document != Some(session.id()) {
            self.document = Some(session.id());
            self.password.clear();
            self.is_open &= self.wants_focus;
        }
        let known = session.model().protection.as_ref();
        if known.is_none() && !self.is_open {
            return;
        }
        heading(ui, language.pick("Ограничение правки", "Restrict editing"));
        let Some(known) = known else {
            self.mode(ui, language);
            let hint = language.pick("Пароль, если нужен", "Password, if needed");
            let entered = self.password(ui, language, hint);
            let note = language.pick(
                "Пароль не шифрует файл, а только мешает случайной правке.",
                "The password does not encrypt the file, it only prevents accidental edits.",
            );
            ui.label(RichText::new(note).small().weak());
            let clicked = ui.button(language.pick("Ограничить", "Restrict")).clicked();
            if clicked || entered {
                let password = std::mem::take(&mut self.password);
                let action = Action::Protection(Some(self.mode), password);
                output.push(Request::Commit(action));
            }
            return;
        };
        let title = language.pick("Разрешено:", "Allowed:");
        let mode = known.mode.label().get(language);
        ui.label(
            RichText::new(format!("{title} {mode}"))
                .strong()
                .color(kit.colors.warning),
        );
        let entered = known.lock.is_some()
            && self.password(ui, language, language.pick("Пароль", "Password"));
        let title = language.pick("Снять ограничение", "Stop restricting");
        if ui.button(title).clicked() || entered {
            let password = std::mem::take(&mut self.password);
            output.push(Request::Commit(Action::Protection(None, password)));
        }
        self.wants_focus = false;
    }

    fn mode(&mut self, ui: &mut Ui, language: Language) {
        let shown = ComboBox::from_id_salt("protection_mode")
            .selected_text(self.mode.label().get(language))
            .show_ui(ui, |ui| {
                for mode in ProtectionMode::ALL {
                    ui.selectable_value(&mut self.mode, mode, mode.label().get(language));
                }
            });
        shown.response.widget_info(|| {
            let name = language.pick("Что разрешено", "What is allowed");
            egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name)
        });
    }

    /// Поле пароля. Возвращает, что в нём нажали Enter.
    fn password(&mut self, ui: &mut Ui, language: Language, hint: &str) -> bool {
        let field = ro_view_kit::singleline(&mut self.password)
            .password(true)
            .hint_text(hint)
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        field.widget_info(|| {
            let name = language.pick("Пароль ограничения", "Restriction password");
            egui::WidgetInfo::labeled(egui::Role::TextInput, true, name)
        });
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
    }
}
