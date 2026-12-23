//! Рассылка: таблица получателей, поля и просмотр значений.

use std::sync::Arc;

use egui::{Button, ComboBox, DragValue, RichText, Ui};
use ro_i18n::tr;
use ro_session::{DocumentId, Revision};
use ro_shell::{Action, Command};
use ro_view_kit::Kit;
use ro_writer::{FieldEdit, WriterSession};

use crate::inspector::heading;
use crate::mailing::Recipients;
use crate::request::Request;

/// Больше кнопок со столбцами на панели не разобрать.
const MAX_COLUMNS: usize = 40;

#[derive(Default)]
pub struct Editor {
    open: Option<DocumentId>,
    is_wanted: bool,
    key: Option<(DocumentId, Revision)>,
    /// Поля документа для этой ревизии.
    fields: Vec<String>,
    recipients: Option<Arc<Recipients>>,
    /// Просматриваемая строка с единицы.
    record: usize,
    name: String,
}

impl Editor {
    pub fn open(&mut self) {
        self.is_wanted = true;
    }

    pub fn set(&mut self, recipients: Arc<Recipients>) {
        self.recipients = Some(recipients);
        self.record = 1;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &WriterSession,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let was_wanted = std::mem::take(&mut self.is_wanted);
        if was_wanted {
            self.open = Some(session.id());
        }
        if self.open != Some(session.id()) {
            return;
        }
        let key = (session.id(), session.revision());
        if self.key != Some(key) {
            self.fields = session.model().merge_fields();
            self.key = Some(key);
        }
        heading(ui, language.pick("Рассылка", "Mail merge"));
        if was_wanted {
            ui.scroll_to_cursor(None);
        }
        let known = self.recipients.clone();
        let known = known.filter(|own| own.document == session.id());
        if let Some(own) = &known {
            let name = own.path.file_name().unwrap_or_default().to_string_lossy();
            ui.label(RichText::new(name).strong());
            if own.sheets.len() > 1 {
                sheets(ui, own, output);
            }
        }
        let pick = match known.is_some() {
            true => language.pick("Другая таблица…", "Another table…"),
            false => language.pick("Выбрать таблицу…", "Choose a table…"),
        };
        if ui.button(pick).clicked() {
            output.push(Request::PickRecipients);
        }
        self.columns(ui, kit, known.as_deref(), output);
        let Some(own) = known else {
            return;
        };
        self.preview(ui, kit, &own);
        let can_merge = !own.table.rows.is_empty() && !self.fields.is_empty();
        ui.horizontal_wrapped(|ui| {
            for (is_pdf, title) in [
                (false, language.pick("Документы Word…", "Word documents…")),
                (true, language.pick("Файлы PDF…", "PDF files…")),
            ] {
                if ui.add_enabled(can_merge, Button::new(title)).clicked() {
                    output.push(Request::SendOut(Arc::clone(&own), is_pdf));
                }
            }
        });
        let hint = language.pick(
            "Имя файла может содержать столбец: Письмо {Имя}.",
            "The file name may contain a column: Letter {Name}.",
        );
        ui.label(RichText::new(hint).weak());
        if ui.button(language.pick("Закрыть", "Close")).clicked() {
            self.open = None;
        }
    }

    /// Кнопки столбцов. Без таблицы имя столбца набирают.
    fn columns(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        known: Option<&Recipients>,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let mut insert = |name: String| {
            let edit = Action::Fields(FieldEdit::Merge(name));
            output.push(Command::Edit(edit).into());
        };
        ui.label(language.pick("Вставить поле", "Insert a field"));
        if let Some(own) = known {
            ui.horizontal_wrapped(|ui| {
                let names = own.table.columns.iter().filter(|name| !name.is_empty());
                for name in names.take(MAX_COLUMNS) {
                    if ui.button(name).clicked() {
                        insert(name.clone());
                    }
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            let title = language.pick("Название столбца", "Column name");
            let field = ro_view_kit::singleline(&mut self.name)
                .hint_text(title)
                .desired_width(140.0);
            ui.add(field)
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, title));
            let can_add = !self.name.trim().is_empty();
            let add = Button::new(language.pick("Вставить", "Insert"));
            if ui.add_enabled(can_add, add).clicked() {
                insert(std::mem::take(&mut self.name));
            }
        });
    }

    /// Значения полей документа для одной строки.
    fn preview(&mut self, ui: &mut Ui, kit: &Kit, own: &Recipients) {
        let language = kit.language;
        let count = own.table.rows.len();
        if count == 0 {
            let empty = language.pick("В таблице нет строк.", "The table has no rows.");
            ui.label(empty);
            return;
        }
        self.record = self.record.clamp(1, count);
        ui.horizontal(|ui| {
            let title = ui.label(language.pick("Строка", "Row"));
            ui.add(DragValue::new(&mut self.record).range(1..=count))
                .labelled_by(title.id);
            ui.label(tr!(language, "из {count}", "of {count}"));
        });
        let record = own.table.record(self.record - 1);
        for name in &self.fields {
            match record.get(&name.to_lowercase()) {
                Some(value) => ui.label(format!("{name}: {value}")),
                None => {
                    let missing = tr!(
                        language,
                        "{name}: нет такого столбца",
                        "{name}: no such column"
                    );
                    ui.colored_label(ui.visuals().warn_fg_color, missing)
                }
            };
        }
    }
}

fn sheets(ui: &mut Ui, own: &Recipients, output: &mut Vec<Request>) {
    ComboBox::from_id_salt("recipient sheet")
        .selected_text(&own.sheet)
        .show_ui(ui, |ui| {
            for name in &own.sheets {
                let is_own = *name == own.sheet;
                if ui.selectable_label(is_own, name).clicked() && !is_own {
                    output.push(Request::ReadRecipients(
                        own.document,
                        own.path.clone(),
                        name.clone(),
                    ));
                }
            }
        });
}
