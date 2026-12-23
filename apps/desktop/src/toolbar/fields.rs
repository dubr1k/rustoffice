//! Кнопка полей документа.

use egui::{Button, Popup, Ui};
use ro_documents::OpenDocument;
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, icon_button};
use ro_writer::{CaptionKind, ControlSort, FieldEdit, FieldKind};

use super::Tools;

impl Tools<'_> {
    pub(super) fn fields(&mut self, ui: &mut Ui) {
        let language = self.language;
        let title = language.pick(
            "Оглавление, подписи и поля",
            "Contents, captions and fields",
        );
        let button = icon_button(ui, Icon::Field, title, self.document.read_only().is_none());
        let can_block = match self.document {
            OpenDocument::Writer(opened) => {
                let session = &opened.session;
                session.model().can_insert_block(session.selection())
            }
            _ => false,
        };
        let fields = |edit| Command::Edit(Action::Fields(edit));
        let mut wanted: Option<Command> = None;
        Popup::menu(&button).show(|ui| {
            let contents = language.pick("Оглавление", "Table of contents");
            if ui.add_enabled(can_block, Button::new(contents)).clicked() {
                wanted = Some(fields(FieldEdit::Contents(3)));
            }
            ui.menu_button(language.pick("Подпись", "Caption"), |ui| {
                for kind in CaptionKind::ALL {
                    if ui.button(kind.title().get(language)).clicked() {
                        wanted = Some(fields(FieldEdit::Caption(kind)));
                    }
                }
            });
            ui.add_enabled_ui(can_block, |ui| {
                ui.menu_button(
                    language.pick("Список подписей", "List of captions"),
                    |ui| {
                        for kind in CaptionKind::ALL {
                            if ui.button(kind.title().get(language)).clicked() {
                                wanted = Some(fields(FieldEdit::CaptionList(kind)));
                            }
                        }
                    },
                );
            });
            let reference = language.pick("Перекрёстная ссылка…", "Cross-reference…");
            if ui.button(reference).clicked() {
                wanted = Some(Command::EditReference);
            }
            let mark = language.pick("Элемент указателя…", "Index entry…");
            if ui.button(mark).clicked() {
                wanted = Some(Command::EditIndex);
            }
            let index = language.pick("Предметный указатель", "Index");
            if ui.add_enabled(can_block, Button::new(index)).clicked() {
                wanted = Some(fields(FieldEdit::Index(2)));
            }
            let sources = language.pick("Источники и ссылки…", "Sources and citations…");
            if ui.button(sources).clicked() {
                wanted = Some(Command::EditSources);
            }
            if ui
                .button(language.pick("Рассылка…", "Mail merge…"))
                .clicked()
            {
                wanted = Some(Command::EditMailing);
            }
            ui.menu_button(
                language.pick("Элемент управления", "Content control"),
                |ui| {
                    for sort in ControlSort::ALL {
                        if ui.button(sort.kind().title().get(language)).clicked() {
                            wanted = Some(Command::Edit(Action::NewControl(sort)));
                        }
                    }
                },
            );
            ui.menu_button(language.pick("Поле", "Field"), |ui| {
                for kind in FieldKind::ALL {
                    if ui.button(kind.title().get(language)).clicked() {
                        wanted = Some(fields(FieldEdit::Insert(kind)));
                    }
                }
            });
            ui.separator();
            let update = language.pick("Обновить все поля", "Update all fields");
            if ui.button(update).clicked() {
                wanted = Some(fields(FieldEdit::Refresh));
            }
            if wanted.is_some() {
                ui.close();
            }
        });
        if let Some(command) = wanted {
            self.output.push(command.into());
        }
    }
}
