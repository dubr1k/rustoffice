//! Стиль абзаца и текста: выбор, создание, правка и удаление.

use egui::{Button, ComboBox, Label, Popup, RichText, Ui};
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_shell::{Action, Align, Command};
use ro_view_kit::{Icon, Kit, icon_button, illustrated, toggle_button};
use ro_writer::{
    Alignment, Document, FormatChange, PageRule, Style, StyleChange, StyleEdit, StyleKind,
    WriterSession,
};

use super::layout;
use crate::bar::hint;
use crate::inspector::{grid, heading};
use crate::request::Request;
use crate::swatches;

#[derive(Default)]
pub struct Editor {
    document: Option<DocumentId>,
    /// Имя нового стиля, пока его набирают.
    adding: Option<(String, StyleKind)>,
    wants_focus: bool,
    /// Стиль, свойства которого открыты.
    open: Option<String>,
    /// Имя открытого стиля в поле ввода.
    name: Option<String>,
}

fn change(id: &str, change: StyleChange) -> Request {
    let edit = StyleEdit::Change(id.to_owned(), change);
    Request::Commit(Action::Styling(edit))
}

impl Editor {
    /// Открывает поле с именем нового стиля.
    pub fn open_new(&mut self) {
        self.adding = Some((String::new(), StyleKind::Paragraph));
        self.wants_focus = true;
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
        let document = session.model();
        if self.document != Some(session.id()) {
            let adding = self.adding.take().filter(|_| self.wants_focus);
            *self = Self {
                document: Some(session.id()),
                adding,
                wants_focus: self.wants_focus,
                ..Self::default()
            };
        }
        let selection = session.selection();
        let start = document.ordered(selection).0;
        let Ok(paragraph) = document.paragraph(start.paragraph) else {
            return;
        };
        let direct = match selection.is_caret() {
            true => paragraph.content.format_before(start.offset),
            false => paragraph.content.format_after(start.offset),
        };
        let current = document.style_of(paragraph);
        let character = direct.style.as_deref().and_then(|id| document.style(id));
        heading(ui, language.pick("Стиль", "Style"));
        ui.add_enabled_ui(editable, |ui| {
            grid(ui, "style", |ui| {
                choose(ui, language, document, current, output);
                choose_text(ui, language, document, character, output);
            });
        });
        if !editable {
            return;
        }
        let chosen = character.or(current);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 5.;
            ui.spacing_mut().item_spacing.x = 4.;
            if ui
                .add(illustrated(Icon::NewStyle, language.pick("Новый…", "New…")))
                .clicked()
            {
                self.open_new();
            }
            let adopt = illustrated(Icon::ParagraphStyles, language.pick("Обновить", "Update"));
            let adopt = ui.add_enabled(document.can_adopt_style(selection), adopt);
            let hint = language.pick(
                "Перенести оформление абзаца в его стиль",
                "Move the paragraph formatting into its style",
            );
            if adopt.on_hover_text(hint).clicked() {
                output.push(Action::Styling(StyleEdit::Adopt).into());
            }
            if let Some(style) = chosen {
                let is_open = self.open.as_deref() == Some(&style.id);
                let name = language.pick("Свойства", "Properties");
                if ui
                    .add(illustrated(Icon::Inspector, name).selected(is_open))
                    .clicked()
                {
                    self.open = (!is_open).then(|| style.id.clone());
                    self.name = None;
                }
            }
        });
        self.create(ui, language, output);
        // Свойства показывают стиль у курсора и следуют за ним.
        if self.open.is_some()
            && let Some(style) = chosen
        {
            if self.open.as_deref() != Some(&style.id) {
                self.open = Some(style.id.clone());
                self.name = None;
            }
            ui.group(|ui| {
                ui.push_id("style properties", |ui| {
                    self.properties(ui, kit, document, style, output);
                });
            });
        }
    }

    fn create(&mut self, ui: &mut Ui, language: Language, output: &mut Vec<Request>) {
        let Some((name, kind)) = &mut self.adding else {
            return;
        };
        let title = language.pick("Имя нового стиля", "New style name");
        let field = ro_view_kit::singleline(name).hint_text(title);
        let field = ui.add(field.desired_width(f32::INFINITY));
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, title));
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        let is_entered =
            field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let is_cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
        ui.horizontal(|ui| {
            for (value, label) in [
                (StyleKind::Paragraph, language.pick("Абзац", "Paragraph")),
                (StyleKind::Character, language.pick("Текст", "Text")),
            ] {
                ui.radio_value(kind, value, label);
            }
        });
        let mut is_done = field.has_focus() && is_cancelled;
        ui.horizontal(|ui| {
            let is_ready = !name.trim().is_empty();
            let add = Button::new(language.pick("Создать", "Create"));
            let is_added = ui.add_enabled(is_ready, add).clicked();
            if is_ready && (is_added || is_entered) {
                let edit = StyleEdit::Create(name.trim().to_owned(), *kind);
                output.push(Request::Commit(Action::Styling(edit)));
                is_done = true;
            }
            is_done |= ui.button(language.pick("Отмена", "Cancel")).clicked();
        });
        if is_done {
            self.adding = None;
        }
    }

    fn properties(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        document: &Document,
        style: &Style,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let is_paragraph = style.kind == StyleKind::Paragraph;
        grid(ui, "style look", |ui| {
            if style.is_custom {
                let label = language.pick("Имя", "Name");
                ui.label(RichText::new(label).weak());
                let mut name = self.name.take().unwrap_or_else(|| style.name.clone());
                let field = ui.add(ro_view_kit::singleline(&mut name).desired_width(150.0));
                field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
                if field.lost_focus() && name.trim() != style.name {
                    output.push(change(&style.id, StyleChange::Name(name)));
                } else if field.has_focus() {
                    self.name = Some(name);
                }
                ui.end_row();
            }
            self.relatives(ui, language, document, style, output);
            font(ui, kit, style, output);
            if is_paragraph {
                align(ui, language, style, output);
                layout::spacing(
                    ui,
                    language,
                    &style.paragraph,
                    &style.own.paragraph,
                    &mut |edit| {
                        output.push(change(&style.id, StyleChange::Layout(edit)));
                    },
                );
            }
        });
        if is_paragraph {
            super::rules(
                ui,
                language,
                &style.paragraph,
                &mut |rule: PageRule, value| {
                    output.push(change(&style.id, StyleChange::Rule(rule, value)));
                },
            );
        }
        if !style.is_custom {
            return;
        }
        let lock = document.style_lock(&style.id);
        let remove = Button::new(language.pick("Удалить стиль", "Delete style"));
        if ui.add_enabled(lock.is_none(), remove).clicked() {
            let edit = StyleEdit::Remove(style.id.clone());
            output.push(Request::Commit(Action::Styling(edit)));
        }
        if let Some(reason) = lock {
            let reason = RichText::new(reason.get(language)).small().weak();
            ui.add(Label::new(reason).wrap());
        }
    }

    /// Образец и стиль следующего абзаца.
    fn relatives(
        &self,
        ui: &mut Ui,
        language: Language,
        document: &Document,
        style: &Style,
        output: &mut Vec<Request>,
    ) {
        let none = language.pick("Нет", "None");
        let same = language.pick("Тот же", "Same style");
        type Make = fn(Option<String>) -> StyleChange;
        let rows: [(&str, &str, &Option<String>, Make, bool); 2] = [
            (
                language.pick("Основан на", "Based on"),
                none,
                &style.parent,
                StyleChange::Parent,
                true,
            ),
            (
                language.pick("Следующий", "Next"),
                same,
                &style.next,
                StyleChange::Next,
                style.kind == StyleKind::Paragraph,
            ),
        ];
        for (label, empty, current, make, is_shown) in rows {
            if !is_shown {
                continue;
            }
            ui.label(RichText::new(label).weak());
            let known = current.as_deref().and_then(|id| document.style(id));
            let title = known.map_or(empty.into(), |style| style.display_name(language));
            ComboBox::from_id_salt(label)
                .width(150.0)
                .truncate()
                .selected_text(title)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(known.is_none(), empty).clicked() && known.is_some() {
                        output.push(change(&style.id, make(None)));
                    }
                    let others = document.styles.iter();
                    for other in others.filter(|other| other.kind == style.kind) {
                        let is_on = known.is_some_and(|known| known.id == other.id);
                        let name = other.display_name(language);
                        if ui.selectable_label(is_on, name).clicked() && !is_on {
                            output.push(change(&style.id, make(Some(other.id.clone()))));
                        }
                    }
                });
            ui.end_row();
        }
    }
}

fn choose(
    ui: &mut Ui,
    language: Language,
    document: &Document,
    current: Option<&Style>,
    output: &mut Vec<Request>,
) {
    ui.label(RichText::new(language.pick("Абзац", "Paragraph")).weak());
    let name = current.map(|style| style.display_name(language));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        if let Some(action) =
            crate::toolbar::styles::paragraph(ui, language, document, &name.unwrap_or_default())
        {
            output.push(action.into());
        }
    });
    ui.end_row();
}

/// Символьные стили есть не в каждом документе.
fn choose_text(
    ui: &mut Ui,
    language: Language,
    document: &Document,
    current: Option<&Style>,
    output: &mut Vec<Request>,
) {
    let styles = document.styles.iter();
    let mut styles = styles
        .filter(|style| style.kind == StyleKind::Character)
        .peekable();
    if styles.peek().is_none() {
        return;
    }
    ui.label(RichText::new(language.pick("Текст", "Text")).weak());
    let none = language.pick("Нет", "None");
    let name = current.map_or(none.into(), |style| style.display_name(language));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        let names: Vec<_> = std::iter::once(none.to_owned())
            .chain(
                styles
                    .clone()
                    .map(|s| s.display_name(language).into_owned()),
            )
            .collect();
        if let Some(choice) = crate::toolbar::typeface::pick(
            ui,
            language.pick("Стиль текста", "Character style"),
            &names,
            &name,
            false,
        ) && let Some(i) = names.iter().position(|n| *n == choice)
        {
            let id = i
                .checked_sub(1)
                .and_then(|i| styles.nth(i))
                .map(|s| s.id.clone());
            output.push(Action::TextStyle(id).into());
        }
    });
    ui.end_row();
}

fn font(ui: &mut Ui, kit: &mut Kit, style: &Style, output: &mut Vec<Request>) {
    let language = kit.language;
    let fonts = kit.fonts.families();
    let mut send = |edit: FormatChange| output.push(change(&style.id, StyleChange::Text(edit)));
    let look = &style.text;
    ui.label(RichText::new(language.pick("Шрифт", "Font")).weak());
    let current = look.font.as_deref().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.;
        ui.push_id(&style.id, |ui| {
            if let Some(name) = crate::toolbar::stepper::with_list(ui, |ui| {
                crate::toolbar::typeface::family(ui, language, &fonts, current)
            }) {
                send(FormatChange::Font(name));
            }
        });
    });
    ui.end_row();
    let size = look.half_points.map(|half| f64::from(half) / 2.0);
    if let Some(size) = super::size(ui, language, size) {
        send(FormatChange::HalfPoints((size * 2.0).round() as u16));
    }
    ui.label(RichText::new(language.pick("Начертание", "Typeface")).weak());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        type Make = fn(bool) -> FormatChange;
        let letters: [(RichText, &str, Option<bool>, Make); 4] = [
            (
                RichText::new(language.pick("Ж", "B")).strong(),
                language.pick("Полужирный", "Bold"),
                look.bold,
                FormatChange::Bold,
            ),
            (
                RichText::new(language.pick("К", "I")).italics(),
                language.pick("Курсив", "Italic"),
                look.italic,
                FormatChange::Italic,
            ),
            (
                RichText::new(language.pick("Ч", "U")).underline(),
                language.pick("Подчёркнутый", "Underline"),
                look.underline,
                FormatChange::Underline,
            ),
            (
                RichText::new("S").strikethrough(),
                language.pick("Зачёркнутый", "Strikethrough"),
                look.strike,
                FormatChange::Strike,
            ),
        ];
        for (text, title, value, make) in letters {
            let is_on = value == Some(true);
            let button = ui.add(Button::new(text).selected(is_on));
            button.widget_info(|| {
                egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, is_on, title)
            });
            if button.on_hover_text(title).clicked() {
                send(make(!is_on));
            }
        }
        let title = language.pick("Цвет текста", "Text color");
        let button = icon_button(ui, Icon::Letter, title, true);
        Popup::menu(&button).show(|ui| {
            if let Some(color) = swatches::plain(ui, language, 4) {
                send(FormatChange::Color(color));
                ui.close();
            }
        });
    });
    ui.end_row();
}

fn align(ui: &mut Ui, language: Language, style: &Style, output: &mut Vec<Request>) {
    ui.label(RichText::new(language.pick("Выравнивание", "Alignment")).weak());
    let current = style.paragraph.alignment.unwrap_or_default();
    let is_mac = ui.ctx().os().is_mac();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (icon, align, value) in [
            (Icon::AlignStart, Align::Start, Alignment::Start),
            (Icon::AlignCenter, Align::Center, Alignment::Center),
            (Icon::AlignEnd, Align::End, Alignment::End),
            (Icon::Justify, Align::Justify, Alignment::Justify),
        ] {
            let title = hint(&Command::Edit(Action::Align(align)), language, is_mac);
            let is_on = current == value;
            if toggle_button(ui, icon, &title, is_on).clicked() && !is_on {
                output.push(change(&style.id, StyleChange::Align(value)));
            }
        }
    });
    ui.end_row();
}
