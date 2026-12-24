//! Направляет системные команды в активный редактор или в отдельное поле.
//! AppKit не хранит текст документов и не заводит NSUndoManager для них.

use egui::{Context, Event, Key, Modifiers, ViewportCommand};
use ro_shell::{Action, Command};

use crate::{App, keys};

mod trackpad;
pub(crate) use trackpad::Trackpad;

impl App {
    /// Подключаем обработчик Finder после появления контекста окна.
    pub fn with_open_documents(mut self, ctx: &Context, files: ro_macos::OpenDocuments) -> Self {
        let ctx = ctx.clone();
        files.on_open(move || ctx.request_repaint());
        self.open_documents = Some(files);
        self
    }

    pub(super) fn system_commands(&mut self, ctx: &Context) {
        if !self.is_asking()
            && self.present.is_none()
            && !self.is_quitting
            && let Some(files) = &self.open_documents
        {
            let files: Vec<_> = files.pending().collect();
            self.enqueue(files);
        }
        let Some(native) = &self.native else { return };
        let commands: Vec<_> = native.pending().collect();
        for command in commands {
            if ctx.text_edit_focused() && keys::belongs_to_field(&command) {
                if matches!(command, Command::Paste | Command::PastePlain) {
                    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                } else if let Some(event) = field_event(&command) {
                    ctx.input_mut(|input| input.events.push(event));
                }
            } else if !self.is_asking() && self.present.is_none() && self.palette.is_none() {
                self.submit(ctx, command.into());
            }
        }
    }

    pub(super) fn sync_controls(&mut self, ctx: &Context) {
        let field = ctx.text_edit_focused();
        let modal = self.is_asking() || self.present.is_some() || self.palette.is_some();
        let Some(native) = &mut self.native else {
            return;
        };
        let document = self.window.active().map(|tab| &tab.document);
        native.sync(&self.window, |command| {
            if field && keys::belongs_to_field(command) {
                return matches!(command, Command::Paste | Command::PastePlain)
                    || field_event(command).is_some();
            }
            !modal && command.is_available(document)
        });
    }
}

fn field_event(command: &Command) -> Option<Event> {
    let primary = Modifiers::MAC_CMD | Modifiers::COMMAND;
    let (key, modifiers) = match command {
        Command::Copy => return Some(Event::Copy),
        Command::Cut => return Some(Event::Cut),
        Command::Edit(Action::SelectAll) => (Key::A, primary),
        Command::Edit(Action::Undo) => (Key::Z, primary),
        Command::Edit(Action::Redo) => (Key::Z, primary | Modifiers::SHIFT),
        Command::Edit(Action::Delete) => (Key::Delete, Modifiers::NONE),
        _ => return None,
    };
    Some(Event::Key {
        key,
        modifiers,
        pressed: true,
        repeat: false,
        physical_key: None,
    })
}
