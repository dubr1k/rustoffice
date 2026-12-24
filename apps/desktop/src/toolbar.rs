//! Панель команд. Набор кнопок зависит от вида документа.

use std::sync::Arc;

use egui::{Align as Side, Layout, Popup, Ui, vec2};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::Language;
use ro_latex_view::Mode as Paged;
use ro_markdown_view::Mode;
use ro_pdf::AnnotationKind;
use ro_sheets::NumberFormat;
use ro_shell::actions::{CellAction, PageAction};
use ro_shell::{Action, Align, Command, ListKind, Panel, Tab, TextState, Window, actions};
use ro_view_kit::{Icon, Kit, icon_button, rgb, toggle_button};
use ro_writer::LayoutEdit;

mod charts;
mod fields;
mod figures;
mod ocr;
mod overflow;
mod ribbon;
mod slides;
pub(crate) mod stepper;
pub(crate) mod styles;
pub(crate) mod typeface;

use crate::bar::hint;
use crate::borders;
use crate::request::Request;
use crate::swatches;
use crate::views::View;

pub use slides::{anchors, arrangement};

const SIZES: [f64; 14] = [
    8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0, 48.0, 72.0,
];

pub fn show(
    ui: &mut Ui,
    kit: &mut Kit,
    window: &Window,
    mut view: Option<&mut View>,
    system_bar: bool,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    if !ribbon::header(ui, kit, window, view.as_deref_mut(), output) {
        return;
    }
    let fonts = kit.fonts.families();
    if window.interface == ro_shell::Interface::Ribbon {
        if let Some(tab) = window.active() {
            ribbon::home(ui, kit, &fonts, (tab, window), view, output);
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.set_height(38.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(tab) = window
            .active()
            .filter(|tab| tab.document.kind() == DocumentKind::Pdf)
        {
            ocr::show(ui, tab, language, output);
            ui.separator();
        }
        let room = (ui.available_width() - if system_bar { 0.0 } else { 72.0 }).max(100.0);
        let key = ui
            .scope_id()
            .with(("tools", window.interface, window.active_id()));
        overflow::row(ui, key, language, room, 38., |ui| {
            if let Some(tab) = window.active() {
                tools(ui, kit, &fonts, (tab, window), view, system_bar, output);
            }
        });
        if system_bar {
            return;
        }
        ui.with_layout(Layout::right_to_left(Side::Center), |ui| {
            let is_mac = ui.ctx().os().is_mac();
            let sides = [
                (Panel::Inspector, Icon::Inspector),
                (Panel::Assistant, Icon::Assistant),
            ];
            for (panel, icon) in sides {
                let command = Command::Toggle(panel);
                let title = hint(&command, language, is_mac);
                if toggle_button(ui, icon, &title, window.panels.shows(panel)).clicked() {
                    output.push(command.into());
                }
            }
        });
    });
}

struct Tools<'a> {
    ribbon: bool,
    language: Language,
    document: &'a OpenDocument,
    state: TextState,
    is_mac: bool,
    output: &'a mut Vec<Request>,
}

impl Tools<'_> {
    fn button(&mut self, ui: &mut Ui, icon: Icon, command: Command) {
        let title = hint(&command, self.language, self.is_mac);
        let enabled = command.is_available(Some(self.document));
        if icon_button(ui, icon, &title, enabled).clicked() {
            self.output.push(command.into());
        }
    }

    /// Буква вместо значка: «Ж» и «К» узнают быстрее рисунка.
    fn letter(&mut self, ui: &mut Ui, text: egui::RichText, action: Action, is_on: bool) {
        let command = Command::Edit(action);
        let title = hint(&command, self.language, self.is_mac);
        let enabled = command.is_available(Some(self.document));
        let button = egui::Button::new(text.size(14.0))
            .min_size(vec2(28.0, 28.0))
            .frame_when_inactive(false)
            .selected(is_on);
        let response = ui.add_enabled(enabled, button);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::accesskit::Role::Button, enabled, is_on, &title)
        });
        if response.on_hover_text(&title).clicked() {
            self.output.push(command.into());
        }
    }

    fn text_table(&mut self, ui: &mut Ui) {
        self.table(ui, |r, c| {
            Action::Layout(LayoutEdit::InsertTable(r as u32, c as u32))
        });
    }

    fn letters(&mut self, ui: &mut Ui, with_underline: bool, with_strike: bool) {
        use egui::RichText;
        let name = |russian, english| RichText::new(self.language.pick(russian, english));
        let letters = [
            (name("Ж", "B").strong(), Action::Bold, self.state.bold),
            (name("К", "I").italics(), Action::Italic, self.state.italic),
            (
                name("Ч", "U").underline(),
                Action::Underline,
                self.state.underline,
            ),
            (
                RichText::new("S").strikethrough(),
                Action::Strike,
                self.state.strike,
            ),
        ];
        for (text, action, is_on) in letters {
            let is_shown = match action {
                Action::Underline => with_underline,
                Action::Strike => with_strike,
                _ => true,
            };
            if is_shown {
                self.letter(ui, text, action, is_on);
            }
        }
    }

    fn size(&mut self, ui: &mut Ui) {
        let enabled = actions::is_available(self.document, &Action::Size(11.0));
        let max = match self.document.kind() {
            DocumentKind::Writer => 1638.,
            DocumentKind::Sheets => 409.,
            _ => 4000.,
        };
        ui.add_enabled_ui(enabled, |ui| {
            ui.push_id(("size", self.document.id()), |ui| {
                stepper::joined(ui, |ui| {
                    let l = self.language;
                    let current = self.state.size;
                    let typed = typeface::size(ui, l, current, max, 50.);
                    let labels = [
                        l.pick("Увеличить кегль", "Increase font size"),
                        l.pick("Уменьшить кегль", "Decrease font size"),
                    ];
                    if let Some(step) =
                        stepper::adjust(ui, l, labels, typed.or(current).unwrap_or(11.), 6.)
                    {
                        let n = step.value.clamp(1., max);
                        if Some(n) != current {
                            let action = Action::Size(n);
                            self.output.push(match step.gesture {
                                Some(key) => Request::Scrub(action, key),
                                None => Request::Commit(action),
                            });
                        }
                    } else if let Some(n) = typed {
                        self.output.push(Request::Commit(Action::Size(n)));
                    }
                });
            });
        });
    }

    fn color(&mut self, ui: &mut Ui, is_background: bool) {
        let language = self.language;
        let probe = match is_background {
            true => Action::Background(None),
            false => Action::Color([0; 3]),
        };
        let enabled = actions::is_available(self.document, &probe);
        let (icon, title) = match is_background {
            true => (Icon::Paint, language.pick("Заливка", "Fill color")),
            false => (Icon::Letter, language.pick("Цвет текста", "Text color")),
        };
        let button = icon_button(ui, icon, title, enabled);
        if !is_background && enabled {
            let mark = button.rect.shrink2(vec2(6.0, 4.0));
            let line = egui::Rect::from_min_max(mark.left_bottom() - vec2(0.0, 2.0), mark.max);
            let color = self.state.color.map_or(ui.visuals().text_color(), rgb);
            ui.painter().rect_filled(line, 1.0, color);
        }
        Popup::menu(&button).show(|ui| {
            let pick = |color: Option<[u8; 3]>| match (is_background, color) {
                (true, color) => Action::Background(color),
                (false, color) => Action::Color(color.unwrap_or_default()),
            };
            if let Some(color) = swatches::plain(ui, language, 4) {
                self.output.push(pick(Some(color)).into());
                ui.close();
            }
            if is_background && ui.button(language.pick("Без заливки", "No fill")).clicked()
            {
                self.output.push(pick(None).into());
            }
        });
    }

    /// Границы ячеек линией, выбранной в панели свойств.
    fn borders(&mut self, ui: &mut Ui) {
        let language = self.language;
        let enabled = self.document.read_only().is_none();
        let title = language.pick("Границы", "Borders");
        let button = icon_button(ui, Icon::Borders, title, enabled);
        Popup::menu(&button).show(|ui| {
            let line = borders::current(ui.ctx());
            for (name, sides, line) in borders::choices(language, line) {
                if ui.button(name).clicked() {
                    let action = CellAction::Borders { sides, line };
                    self.output.push(Action::from(action).into());
                    ui.close();
                }
            }
        });
    }

    /// Перенос текста и объединение ячеек.
    fn cells(&mut self, ui: &mut Ui) {
        let OpenDocument::Sheets(opened) = self.document else {
            return;
        };
        let (book, selection) = (opened.session.model(), opened.session.selection());
        let wrap = book.format(selection.key()).wrap;
        self.toggle(ui, Icon::Wrap, CellAction::Wrap.into(), wrap);
        // Повторное нажатие разделяет объединённую ячейку.
        let layout = book.layout(selection.sheet);
        let is_merged = layout.is_some_and(|layout| layout.merged.contains(&selection.range()))
            || (selection.range().is_single()
                && book.has_merged(selection.sheet, selection.range()));
        let action = match is_merged {
            true => CellAction::Split,
            false => CellAction::Merge { discard: false },
        };
        self.toggle(ui, Icon::Merge, action.into(), is_merged);
    }

    fn font(&mut self, ui: &mut Ui, fonts: &Arc<[String]>, action: impl Fn(String) -> Action) {
        let language = self.language;
        let enabled = actions::is_available(self.document, &action(String::new()));
        let current = self.state.font.as_deref().unwrap_or_default();
        ui.add_enabled_ui(enabled, |ui| {
            ui.push_id(("font", self.document.id()), |ui| {
                stepper::joined(ui, |ui| {
                    if let Some(name) = typeface::family(ui, language, fonts, current) {
                        self.output.push(Request::Commit(action(name)));
                    }
                    let labels = [
                        language.pick("Предыдущий шрифт", "Previous font"),
                        language.pick("Следующий шрифт", "Next font"),
                    ];
                    let index = typeface::position(fonts, current);
                    if let Some(step) =
                        stepper::adjust(ui, language, labels, f64::from(index), -14.)
                        && !fonts.is_empty()
                    {
                        let new = if step.gesture.is_some() {
                            (step.value as i32).clamp(0, fonts.len() as i32 - 1)
                        } else {
                            typeface::wrapped(index, step.value as i32, fonts.len()) as i32
                        };
                        let name = &fonts[new as usize];
                        if name != current {
                            let change = action(name.clone());
                            self.output.push(match step.gesture {
                                Some(key) => Request::Scrub(change, key),
                                None => Request::Commit(change),
                            });
                        }
                    }
                });
            });
        });
    }

    fn alignment(&mut self, ui: &mut Ui, with_justify: bool) {
        let choices = [
            (Icon::AlignStart, Align::Start),
            (Icon::AlignCenter, Align::Center),
            (Icon::AlignEnd, Align::End),
            (Icon::Justify, Align::Justify),
        ];
        for (icon, align) in choices {
            if align != Align::Justify || with_justify {
                let is_on = self.state.align == Some(align);
                self.toggle(ui, icon, Action::Align(align), is_on);
            }
        }
    }

    fn lists(&mut self, ui: &mut Ui) {
        let kinds = [
            (Icon::Bullets, ListKind::Bullets),
            (Icon::Numbers, ListKind::Numbers),
        ];
        for (icon, kind) in kinds {
            let is_on = self.state.list == kind;
            // Повторное нажатие убирает список.
            let action = Action::List(if is_on { ListKind::None } else { kind });
            self.toggle(ui, icon, action, is_on);
        }
    }

    fn toggle(&mut self, ui: &mut Ui, icon: Icon, action: Action, is_on: bool) {
        let command = Command::Edit(action);
        let title = hint(&command, self.language, self.is_mac);
        if !command.is_available(Some(self.document)) {
            icon_button(ui, icon, &title, false);
        } else if toggle_button(ui, icon, &title, is_on).clicked() {
            self.output.push(command.into());
        }
    }

    fn style(&mut self, ui: &mut Ui) {
        let language = self.language;
        let enabled = actions::is_available(self.document, &Action::Heading(1));
        let name = |level: u8| match level {
            0 => language.pick("Обычный текст", "Normal text").to_owned(),
            level if self.document.kind() == DocumentKind::Markdown => format!(
                "H{level}  {} {level}",
                language.pick("Заголовок", "Heading")
            ),
            level => format!("{} {level}", language.pick("Заголовок", "Heading")),
        };
        let style = self.state.style.as_deref();
        let current = match self.document {
            OpenDocument::Writer(opened) => {
                let style = style.and_then(|id| opened.session.model().style(id));
                style.map(|style| style.display_name(language).into_owned())
            }
            _ => None,
        };
        let current = current.unwrap_or_else(|| name(self.state.heading));
        ui.add_enabled_ui(enabled, |ui| {
            ui.push_id(("style", self.document.id()), |ui| {
                let action = if let OpenDocument::Writer(opened) = self.document {
                    styles::paragraph(ui, language, opened.session.model(), &current)
                } else {
                    let highest = match self.document.kind() {
                        DocumentKind::Markdown => 6,
                        DocumentKind::Latex => 5,
                        _ => 3,
                    };
                    let names: Vec<_> = (0..=highest).map(name).collect();
                    typeface::pick(
                        ui,
                        language.pick("Стиль абзаца", "Paragraph style"),
                        &names,
                        &current,
                        false,
                    )
                    .and_then(|choice| names.iter().position(|n| n == &choice))
                    .map(|i| Action::Heading(i as u8))
                };
                if let Some(action) = action {
                    self.output.push(action.into());
                }
            });
        });
    }

    fn number_format(&mut self, ui: &mut Ui) {
        let language = self.language;
        let enabled = actions::is_available(self.document, &Action::NumberFormat(String::new()));
        let OpenDocument::Sheets(opened) = self.document else {
            return;
        };
        let format = opened
            .session
            .model()
            .format(opened.session.selection().key());
        let code = format.number.code();
        let known = number_formats(language);
        let name = known.iter().find(|(_, known)| *known == code);
        let name = name.map_or(code, |(name, _)| name);
        ui.add_enabled_ui(enabled, |ui| {
            ui.push_id(("number format", self.document.id()), |ui| {
                let names: Vec<_> = known.iter().map(|(n, _)| n.to_string()).collect();
                if let Some(choice) = typeface::pick(
                    ui,
                    language.pick("Числовой формат", "Number format"),
                    &names,
                    name,
                    true,
                ) {
                    let next = known
                        .iter()
                        .find(|(n, _)| *n == choice)
                        .map_or(choice.as_str(), |(_, code)| *code);
                    if next != code {
                        self.output
                            .push(Action::NumberFormat(next.to_owned()).into());
                    }
                }
            });
        });
    }
}

/// Число с двумя знаками после запятой.
pub fn fraction(value: f64, language: Language) -> String {
    let text = format!("{}", (value * 100.0).round() / 100.0);
    match language {
        Language::Russian => text.replace('.', ","),
        Language::English => text,
    }
}

/// Частые форматы. Коды — те же, что записывает Excel.
fn number_formats(language: Language) -> Vec<(&'static str, &'static str)> {
    vec![
        (language.pick("Общий", "General"), "General"),
        (language.pick("Целое", "Integer"), "0"),
        (language.pick("Число", "Number"), "0.00"),
        (language.pick("С разделителем", "Thousands"), "#,##0.00"),
        (language.pick("Рубли", "Rubles"), "#,##0.00\" ₽\""),
        (language.pick("Доллары", "Dollars"), "\"$\"#,##0.00"),
        (language.pick("Проценты", "Percent"), "0%"),
        (language.pick("Дата", "Date"), NumberFormat::DATE),
        (language.pick("Время", "Time"), NumberFormat::TIME),
        (language.pick("Текст", "Text"), "@"),
    ]
}

/// Кегль с точностью до сотых пункта.
fn trim(size: f64, language: Language) -> String {
    let text = format!("{}", (size * 100.0).round() / 100.0);
    match language {
        Language::Russian => text.replace('.', ","),
        Language::English => text,
    }
}

fn tools(
    ui: &mut Ui,
    kit: &Kit,
    fonts: &Arc<[String]>,
    (tab, window): (&Tab, &Window),
    view: Option<&mut View>,
    system_bar: bool,
    output: &mut Vec<Request>,
) {
    let mut tools = Tools {
        ribbon: false,
        language: kit.language,
        document: &tab.document,
        state: actions::state(&tab.document),
        is_mac: ui.ctx().os().is_mac(),
        output,
    };
    if !system_bar && window.interface != ro_shell::Interface::Standard {
        tools.button(ui, Icon::Save, Command::Save);
        tools.button(ui, Icon::Undo, Command::Edit(Action::Undo));
        tools.button(ui, Icon::Redo, Command::Edit(Action::Redo));
        ui.separator();
    }
    match tab.document.kind() {
        DocumentKind::Writer => {
            if window.interface == ro_shell::Interface::Compact {
                tools.references_menu(ui);
                tools.marks(ui, window.formatting_marks);
                ui.separator();
            }
            tools.style(ui);
            tools.font(ui, fonts, Action::Font);
            tools.size(ui);
            tools.letters(ui, true, true);
            tools.color(ui, false);
            ui.separator();
            tools.alignment(ui, true);
            tools.paragraph_menu(ui);
            ui.separator();
            tools.lists(ui);
            ui.separator();
            ui.add_space(4.0);
            tools.button(ui, Icon::Image, Command::InsertImage);
            match window.interface {
                ro_shell::Interface::Ribbon => tools.writer_group(ui, window.formatting_marks),
                ro_shell::Interface::Standard => {}
                ro_shell::Interface::Compact => tools.table(ui, |rows, columns| {
                    Action::Layout(LayoutEdit::InsertTable(rows as u32, columns as u32))
                }),
            }
            tools.figures(ui);
            tools.charts(ui);
            tools.fields(ui);
            ui.add_space(8.0);
        }
        DocumentKind::Sheets => {
            tools.number_format(ui);
            tools.font(ui, fonts, |name| CellAction::Font(name).into());
            tools.size(ui);
            tools.letters(ui, true, false);
            tools.color(ui, false);
            tools.color(ui, true);
            tools.borders(ui);
            ui.separator();
            tools.alignment(ui, false);
            tools.cells(ui);
            ui.separator();
            tools.button(ui, Icon::Function, Command::Edit(Action::Recalculate));
            tools.figures(ui);
            tools.charts(ui);
        }
        DocumentKind::Slides => {
            if let OpenDocument::Slides(opened) = &tab.document {
                let is_sorting = view.is_some_and(|view| view.is_sorting());
                tools.slides(ui, &opened.session, fonts, is_sorting);
            }
        }
        DocumentKind::Markdown => {
            if let OpenDocument::Markdown(own) = &tab.document
                && let ro_markdown::Syntax::Code(code) = own.session.model().syntax()
            {
                ui.strong(code.name());
                ui.separator();
                ui.label(kit.language.pick("Исходный текст", "Source text"));
                return;
            }
            if let Some(View::Markdown(view)) = view {
                let language = kit.language;
                for (mode, name) in [
                    (Mode::Source, language.pick("Исходник", "Source")),
                    (Mode::Visual, language.pick("Визуально", "Visual")),
                    (Mode::Split, language.pick("Рядом", "Split")),
                    (Mode::Preview, language.pick("Просмотр", "Preview")),
                ] {
                    ui.selectable_value(&mut view.mode, mode, name);
                }
                ui.separator();
            }
            tools.style(ui);
            tools.letters(ui, true, true);
            tools.text_table(ui);
            ui.separator();
            tools.lists(ui);
            tools.button(ui, Icon::Check, Command::Edit(Action::ToggleTask));
        }
        DocumentKind::Latex => {
            if let Some(View::Latex(view, _)) = view {
                let language = kit.language;
                for (mode, name) in [
                    (Paged::Source, language.pick("Исходник", "Source")),
                    (Paged::Split, language.pick("Рядом", "Split")),
                    (Paged::Pages, language.pick("Страницы", "Pages")),
                ] {
                    ui.selectable_value(&mut view.mode, mode, name);
                }
                ui.separator();
            }
            tools.style(ui);
            tools.letters(ui, false, false);
            ui.separator();
            tools.lists(ui);
        }
        DocumentKind::Pdf => {
            let mark = |kind| Command::Edit(Action::Annotate(kind));
            tools.button(ui, Icon::Highlight, mark(AnnotationKind::Highlight));
            let line = |russian, english| egui::RichText::new(kit.language.pick(russian, english));
            let under = line("Ч", "U").underline();
            tools.letter(
                ui,
                under,
                Action::Annotate(AnnotationKind::Underline),
                false,
            );
            let strike = line("З", "S").strikethrough();
            tools.letter(
                ui,
                strike,
                Action::Annotate(AnnotationKind::Strikeout),
                false,
            );
            let kinds = [
                (Icon::Frame, AnnotationKind::Rectangle),
                (Icon::Note, AnnotationKind::Note),
            ];
            for (icon, kind) in kinds {
                tools.button(ui, icon, mark(kind));
            }
            tools.button(ui, Icon::Text, mark(AnnotationKind::TextBox));
            let is_drawing = view.as_ref().is_some_and(|view| {
                let view = view.pdf();
                view.is_some_and(|view| view.pen.is_some())
            });
            let title = hint(&Command::Pen, tools.language, tools.is_mac);
            if toggle_button(ui, Icon::Pen, &title, is_drawing).clicked() {
                tools.output.push(Command::Pen.into());
            }
            tools.button(ui, Icon::Image, Command::InsertImage);
            ui.separator();
            let is_editing = view.as_deref().and_then(View::pdf);
            let is_editing = is_editing.is_some_and(ro_pdf_view::PdfView::is_editing_content);
            let title = hint(&Command::EditPage, tools.language, tools.is_mac);
            if toggle_button(ui, Icon::Rewrite, &title, is_editing).clicked() {
                tools.output.push(Command::EditPage.into());
            }
            ui.separator();
            tools.button(ui, Icon::Turn, PageAction::Turn(1).into());
            tools.button(ui, Icon::Page, Command::InsertPages);
        }
    }
}

/// Заголовки, которых в файле ещё нет. Стиль появится вместе с первым из них.
pub(crate) fn missing_headings(document: &ro_writer::Document) -> impl Iterator<Item = u8> + '_ {
    (1..=3).filter(|level| document.heading_style(*level).is_none())
}
