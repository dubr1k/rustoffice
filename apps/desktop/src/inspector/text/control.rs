//! Элемент управления у курсора: значение и настройки.

use crate::buttons::pill;
use egui::{Button, CollapsingHeader, ComboBox, TextEdit, Ui};
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_view_kit::Kit;
use ro_writer::{
    Choice, Control, ControlEdit, ControlKind, ControlValue, PlacedControl, WriterSession,
};

use crate::inspector::heading;
use crate::request::Request;

#[derive(Default)]
pub struct Editor {
    key: Option<(DocumentId, Revision, ro_writer::Selection)>,
    known: Vec<PlacedControl>,
    draft: Option<Draft>,
}

/// Правка, которую пользователь ещё не применил.
struct Draft {
    at: usize,
    control: Control,
    /// Строки списка, по одной в строке.
    items: String,
    value: String,
}

impl Draft {
    fn new(at: usize, own: &PlacedControl) -> Self {
        let control = (*own.control).clone();
        let items = match &control.kind {
            ControlKind::List { items, .. } => {
                let items = items.iter().map(|item| item.text.as_str());
                items.collect::<Vec<_>>().join("\n")
            }
            _ => String::new(),
        };
        let value = match &control.kind {
            ControlKind::Date(own) => own.day.clone().unwrap_or_default(),
            _ if own.is_empty() => String::new(),
            _ => own.text.clone(),
        };
        Self {
            at,
            control,
            items,
            value,
        }
    }

    /// Настройки вместе со строками списка.
    fn settings(&self) -> Control {
        let mut control = self.control.clone();
        if let ControlKind::List { items, .. } = &mut control.kind {
            let known = std::mem::take(items);
            let lines = self.items.lines().map(str::trim);
            let lines = lines.filter(|line| !line.is_empty()).map(|line| {
                let same = known.iter().find(|item| item.text == line);
                same.cloned().unwrap_or_else(|| Choice::new(line))
            });
            *items = lines.collect();
        }
        control
    }
}

impl Editor {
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
        let selection = *session.selection();
        let key = (session.id(), session.revision(), selection);
        if self.key != Some(key) {
            self.known = document.controls();
            let here = document.control_at(&selection);
            let at = here.and_then(|here| self.known.iter().position(|own| *own == here));
            self.draft = at.map(|at| Draft::new(at, &self.known[at]));
            self.key = Some(key);
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        let Some(own) = self.known.get(draft.at) else {
            return;
        };
        let id = own.control.id;
        heading(ui, language.pick("Элемент управления", "Content control"));
        let mut commit = |edit| output.push(Request::Commit(Action::Control(edit)));
        ui.horizontal(|ui| {
            let count = self.known.len();
            let back = language.pick("Предыдущий элемент", "Previous control");
            let next = language.pick("Следующий элемент", "Next control");
            if ui.add(pill("‹")).on_hover_text(back).clicked() {
                let at = (draft.at + count - 1) % count;
                commit(ControlEdit::Select(self.known[at].control.id));
            }
            if ui.add(pill("›")).on_hover_text(next).clicked() {
                let at = (draft.at + 1) % count;
                commit(ControlEdit::Select(self.known[at].control.id));
            }
            ui.label(format!("{} / {count}", draft.at + 1));
            ui.label(own.name(language));
        });
        ui.add_enabled_ui(!own.control.is_locked, |ui| {
            if let Some(value) = value(ui, kit, own, &mut draft.value) {
                commit(ControlEdit::Fill(id, value));
            }
        });
        let title = language.pick("Настройки элемента", "Control settings");
        CollapsingHeader::new(title)
            .id_salt("control settings")
            .show(ui, |ui| {
                let control = &mut draft.control;
                let names = [
                    (language.pick("Название", "Title"), &mut control.title),
                    (language.pick("Тег", "Tag"), &mut control.tag),
                ];
                for (name, text) in names {
                    line(ui, name, text);
                }
                match &mut control.kind {
                    ControlKind::List { is_open, .. } => {
                        let name = language.pick("Можно вписать своё", "Allow other values");
                        ui.checkbox(is_open, name);
                        let name = language.pick("Строки списка", "List items");
                        ui.label(name);
                        let field = TextEdit::multiline(&mut draft.items)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY);
                        ui.add(field).widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, name)
                        });
                    }
                    ControlKind::Date(own) => {
                        let name = language.pick("Образец даты", "Date format");
                        line(ui, name, &mut own.pattern);
                    }
                    _ => {}
                }
                let locked = language.pick("Запретить правку содержимого", "Lock the content");
                ui.checkbox(&mut control.is_locked, locked);
                let fixed = language.pick("Запретить удаление элемента", "Prevent deletion");
                ui.checkbox(&mut control.is_fixed, fixed);
                let settings = draft.settings();
                let is_new = settings != *own.control;
                let apply = Button::new(language.pick("Применить", "Apply"));
                if ui.add_enabled(is_new, apply).clicked() {
                    commit(ControlEdit::Change(Box::new(settings)));
                }
            });
        let remove = language.pick("Снять элемент", "Remove control");
        let hint = language.pick("Текст останется", "The text stays");
        let remove = ui.add_enabled(!own.control.is_fixed, Button::new(remove));
        if remove.on_hover_text(hint).clicked() {
            commit(ControlEdit::Remove(id));
        }
    }
}

/// Поле со значением. Возвращает новое значение, когда его выбрали.
fn value(ui: &mut Ui, kit: &Kit, own: &PlacedControl, text: &mut String) -> Option<ControlValue> {
    let language = kit.language;
    let mut output = None;
    let name = own.name(language);
    match &own.control.kind {
        ControlKind::Check(check) => {
            let mut is_on = check.is_on;
            if ui.checkbox(&mut is_on, name).changed() {
                output = Some(ControlValue::Check(is_on));
            }
            return output;
        }
        ControlKind::List { items, .. } => {
            let shown = match own.is_empty() {
                true => language.pick("Не выбрано", "Not chosen"),
                false => own.text.as_str(),
            };
            ComboBox::from_id_salt("control value")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for item in items {
                        let is_on = !own.is_empty() && item.text == own.text;
                        if ui.selectable_label(is_on, &item.text).clicked() && !is_on {
                            output = Some(ControlValue::Text(item.text.clone()));
                        }
                    }
                });
            if items.is_empty() {
                let hint = language.pick(
                    "Добавьте строки списка в настройках.",
                    "Add list items in the settings.",
                );
                ui.label(egui::RichText::new(hint).color(kit.colors.weak));
            }
        }
        _ => {}
    }
    let is_typed = match &own.control.kind {
        ControlKind::List { is_open, .. } => *is_open,
        ControlKind::Rich => false,
        _ => true,
    };
    if is_typed {
        let hint = match &own.control.kind {
            ControlKind::Date(_) => "2026-12-22",
            _ => language.pick("Значение", "Value"),
        };
        let field = ro_view_kit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let is_ready = !text.trim().is_empty();
        let fill = Button::new(language.pick("Заполнить", "Fill in"));
        if ui.add_enabled(is_ready, fill).clicked() || (is_ready && entered) {
            output = Some(ControlValue::Text(text.trim().to_owned()));
        }
    }
    let clear = Button::new(language.pick("Очистить", "Clear"));
    if ui.add_enabled(!own.is_empty(), clear).clicked() {
        output = Some(ControlValue::Empty);
    }
    output
}

fn line(ui: &mut Ui, name: &str, text: &mut String) {
    ui.label(name);
    let field = ro_view_kit::singleline(text).desired_width(f32::INFINITY);
    ui.add(field)
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
}
