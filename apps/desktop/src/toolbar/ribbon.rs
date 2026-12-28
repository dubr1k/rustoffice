//! Разделы ленты используют те же команды и условия доступности, что и меню.
pub(super) mod controls;
mod formulas;
mod home;
mod insert;
mod objects;
mod other;
mod sections;
mod settings;
use egui::{Button, RichText, Ui, vec2};
pub(super) use home::show as home;
use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_shell::{Action, Command, Interface, Panel, Window};
use ro_view_kit::Icon;

use super::{Tools, hint};
use crate::request::Request;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Section {
    Object(objects::Kind),
    File,
    #[default]
    Home,
    Insert,
    Design,
    Layout,
    Formulas,
    Data,
    Transitions,
    Animation,
    Show,
    Pages,
    References,
    Mail,
    Review,
    View,
}

impl Section {
    fn title(self, language: Language) -> &'static str {
        match self {
            Self::Object(object) => object.title(language),
            Self::File => language.pick("Файл", "File"),
            Self::Home => language.pick("Главная", "Home"),
            Self::Insert => language.pick("Вставка", "Insert"),
            Self::Design => language.pick("Конструктор", "Design"),
            Self::Layout => language.pick("Макет", "Layout"),
            Self::Formulas => language.pick("Формулы", "Formulas"),
            Self::Data => language.pick("Данные", "Data"),
            Self::Transitions => language.pick("Переходы", "Transitions"),
            Self::Animation => language.pick("Анимация", "Animations"),
            Self::Show => language.pick("Показ слайдов", "Slide Show"),
            Self::Pages => language.pick("Страницы", "Pages"),
            Self::Mail => language.pick("Рассылки", "Mailings"),
            Self::References => language.pick("Ссылки", "References"),
            Self::Review => language.pick("Рецензирование", "Review"),
            Self::View => language.pick("Вид", "View"),
        }
    }
}

/// Возвращает true, если нужна основная панель редактора.
pub(super) fn header(
    ui: &mut Ui,
    kit: &ro_view_kit::Kit,
    window: &Window,
    view: Option<&mut super::View>,
    output: &mut Vec<Request>,
) -> bool {
    let language = kit.language;
    let Some(tab) = window.active() else {
        return false;
    };
    if window.interface == Interface::Compact {
        return true;
    }
    let mut tools = Tools {
        ribbon: window.interface == Interface::Ribbon,
        language,
        document: &tab.document,
        state: ro_shell::actions::state(&tab.document),
        is_mac: ui.ctx().os().is_mac(),
        output,
    };
    if window.interface == Interface::Standard {
        strip(ui, tab.id(), language, |ui| {
            tools.quick(ui);
            if tab.document.kind() == DocumentKind::Writer {
                ui.separator();
                tools.writer_group(ui, window.formatting_marks);
                ui.separator();
                tools.references_menu(ui);
            }
            ui.separator();
            tools.button(ui, Icon::Search, Command::Find);
            tools.button(ui, Icon::Inspector, Command::Toggle(Panel::Inspector));
            tools.button(ui, Icon::Assistant, Command::Toggle(Panel::Assistant));
        });
        return true;
    }
    let id = ui
        .scope_id()
        .with(("ribbon", window.active_id(), tab.document.kind()));
    let context = objects::selected(&tab.document);
    let previous = id.with("object");
    let regular = id.with("regular");
    let mut current = ui
        .data(|data| data.get_temp::<Section>(id))
        .unwrap_or_default();
    if ui
        .data(|data| data.get_temp::<Option<objects::Kind>>(previous))
        .flatten()
        != context
    {
        current = match context {
            Some(_)
                if matches!(
                    current,
                    Section::Animation | Section::Transitions | Section::Show
                ) =>
            {
                current
            }
            Some(kind) => Section::Object(kind),
            None if matches!(current, Section::Object(_)) => ui
                .data(|data| data.get_temp::<Section>(regular))
                .unwrap_or_default(),
            None => current,
        };
        ui.data_mut(|data| data.insert_temp(previous, context));
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let kind = tab.document.kind();
        for section in sections::tabs(kind)
            .iter()
            .copied()
            .chain(context.map(Section::Object))
        {
            let selected = current == section;
            let name = if section == Section::Layout && kind == DocumentKind::Sheets {
                language.pick("Разметка страницы", "Page Layout")
            } else {
                section.title(language)
            };
            let name = RichText::new(name).size(14.);
            let name = if selected { name.strong() } else { name };
            let response = ui.add(
                Button::new(name)
                    .min_size(vec2(55.0, 26.0))
                    .frame_when_inactive(false)
                    .selected(selected),
            );
            if selected {
                let rect = response.rect.shrink2(vec2(5.0, 0.0));
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    (2.0, ui.visuals().hyperlink_color),
                );
            }
            if response.clicked() {
                current = section;
            }
        }
    });
    if !matches!(current, Section::Object(_)) {
        ui.data_mut(|data| data.insert_temp(regular, current));
    }
    ui.data_mut(|data| data.insert_temp(id, current));
    ui.separator();
    if current == Section::Home {
        return true;
    }
    let motion_pane_open = window.panels.shows(Panel::Inspector)
        && view
            .as_deref()
            .is_some_and(|v| matches!(v, super::View::Slides(s) if s.shows_steps));
    band(ui, id.with(current.title(language)), language, |ui| {
        if current == Section::Formulas {
            formulas::show(ui, &mut tools, view);
        }
        if let Section::Object(kind) = current {
            ui.push_id(id, |ui| objects::show(ui, kit, &mut tools, kind));
        } else {
            tools.section(ui, current, window, motion_pane_open)
        }
    });
    false
}

fn strip(ui: &mut Ui, tab: ro_shell::TabId, l: Language, body: impl FnOnce(&mut Ui)) {
    let key = ui.scope_id().with(("standard", tab));
    super::overflow::row(ui, key, l, ui.available_width(), 34., |ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        body(ui);
    });
}

impl Tools<'_> {
    pub(super) fn references_menu(&mut self, ui: &mut Ui) {
        ui.menu_button(
            self.language.pick("Ссылки ▾", "References ▾"),
            |ui| {
                self.references(ui, true);
            },
        );
    }

    fn references(&mut self, ui: &mut Ui, menu: bool) {
        use ro_writer::{FieldEdit, NoteEdit, NoteKind};
        let commands = [
            Command::EditSources,
            Command::EditNote(Some(NoteKind::Footnote)),
            Command::EditNote(Some(NoteKind::Endnote)),
            Command::Edit(Action::Fields(FieldEdit::Bibliography)),
            Command::Edit(Action::Fields(FieldEdit::Refresh)),
            Command::EditNote(None),
            Command::Edit(Action::Note(NoteEdit::Remove)),
        ];
        for command in commands {
            let enabled = command.is_available(Some(self.document));
            if !enabled
                && matches!(
                    command,
                    Command::EditNote(None) | Command::Edit(Action::Note(_))
                )
            {
                continue;
            }
            let title = hint(&command, self.language, self.is_mac);
            let name = match &command {
                Command::EditSources => self
                    .language
                    .pick("Источники и цитаты…", "Sources and citations…"),
                Command::EditNote(Some(NoteKind::Footnote)) => {
                    self.language.pick("Сноска…", "Footnote…")
                }
                Command::EditNote(Some(NoteKind::Endnote)) => {
                    self.language.pick("Концевая сноска…", "Endnote…")
                }
                Command::Edit(Action::Fields(FieldEdit::Bibliography)) => {
                    self.language.pick("Список литературы", "Bibliography")
                }
                _ => title.split(" (").next().unwrap_or(&title),
            };
            if ui
                .add_enabled(
                    enabled,
                    Button::new(name)
                        .min_size(vec2(0.0, 26.0))
                        .frame_when_inactive(false),
                )
                .on_hover_text(title)
                .clicked()
            {
                self.output.push(command.into());
                if menu {
                    ui.close();
                }
            }
        }
    }

    fn quick(&mut self, ui: &mut Ui) {
        self.button(ui, Icon::Open, Command::Open);
        self.button(ui, Icon::Save, Command::Save);
        ui.separator();
        self.button(ui, Icon::Undo, Command::Edit(Action::Undo));
        self.button(ui, Icon::Redo, Command::Edit(Action::Redo));
        ui.separator();
        self.named(ui, &[Command::Cut, Command::Copy, Command::Paste]);
    }

    fn named(&mut self, ui: &mut Ui, commands: &[Command]) {
        for command in commands {
            let title = hint(command, self.language, self.is_mac);
            let label = title.split(" (").next().unwrap_or(&title);
            if label.is_empty() {
                continue;
            }
            let enabled = command.is_available(Some(self.document));
            let button = Button::new(label)
                .min_size(vec2(0.0, 28.0))
                .frame_when_inactive(false);
            if ui
                .add_enabled(enabled, button)
                .on_hover_text(&title)
                .clicked()
            {
                self.output.push(command.clone().into());
            }
        }
    }
}
fn band(ui: &mut Ui, key: egui::Id, l: Language, body: impl FnOnce(&mut Ui)) {
    super::overflow::row(ui, key, l, ui.available_width(), controls::HEIGHT, |ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        body(ui);
    });
}
