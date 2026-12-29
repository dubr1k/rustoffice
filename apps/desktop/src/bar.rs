//! Верхняя полоса: вкладки, новый документ и меню приложения.

pub(crate) mod symbol;

use egui::{Align, Layout, Popup, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
use ro_documents::DocumentKind;
use ro_i18n::{Language, tr};
use ro_shell::{Command, Entry, ExportFormat, Panel, Tab, TabId, Theme, Window, catalog, shortcut};
use ro_view_kit::{Icon, KindColor, Kit, icon_button, paint_icon};

use crate::library::Library;
use crate::request::Request;
use crate::start::{files, templates};
use crate::windows::Neighbour;

const HEIGHT: f32 = 32.0;

pub(crate) fn code_language(tab: &Tab) -> Option<ro_markdown::CodeLanguage> {
    if let ro_documents::OpenDocument::Markdown(own) = &tab.document
        && let ro_markdown::Syntax::Code(code) = own.session.model().syntax()
    {
        return Some(code);
    }
    None
}

pub fn source_language(tab: &Tab) -> Option<&'static str> {
    code_language(tab).map(ro_markdown::CodeLanguage::name)
}

pub(super) fn editor_color(tab: &Tab) -> KindColor {
    match code_language(tab) {
        Some(ro_markdown::CodeLanguage::Plain) => KindColor::Plain,
        Some(_) => KindColor::Code,
        None => kind_look(tab.document.kind()).1,
    }
}

pub fn kind_look(kind: DocumentKind) -> (Icon, KindColor) {
    match kind {
        DocumentKind::Writer => (Icon::Text, KindColor::Writer),
        DocumentKind::Sheets => (Icon::Table, KindColor::Sheets),
        DocumentKind::Slides => (Icon::Slide, KindColor::Slides),
        DocumentKind::Markdown => (Icon::Mark, KindColor::Markdown),
        DocumentKind::Latex => (Icon::Function, KindColor::Latex),
        DocumentKind::Pdf => (Icon::Page, KindColor::Pdf),
    }
}

/// Название команды вместе с сочетанием клавиш.
pub fn hint(command: &Command, language: Language, is_mac: bool) -> String {
    let entry = catalog().iter().find(|entry| entry.command == *command);
    let title = entry.map_or("", |entry| entry.title.get(language));
    with_shortcut(title, command, is_mac)
}

fn with_shortcut(title: &str, command: &Command, is_mac: bool) -> String {
    match shortcut(command) {
        Some(keys) => format!("{title} ({})", keys.label(is_mac)),
        None => title.to_owned(),
    }
}

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    window: &Window,
    neighbours: &[Neighbour],
    library: &Library,
    own: &[std::path::PathBuf],
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    ui.horizontal(|ui| {
        ui.set_height(HEIGHT);
        if window.active_id().is_some() {
            crate::brand::show(ui, false, kit.colors.is_dark);
        }
        // При нескольких документах оставляем место их вкладкам. Палитра
        // остаётся доступна по значку клавиатуры и сочетанию клавиш.
        let expanded = ui.available_width() >= 820.0
            && (window.tabs().len() <= 3 || ui.available_width() >= 1440.);

        // В ленточном интерфейсе под значком уже есть вкладка с этим названием.
        let full_review =
            ui.available_width() >= 1080. && window.interface != ro_shell::Interface::Ribbon;
        let buttons = if window.active_id().is_some() {
            // Инспектор, навигация, рецензирование, версии, фокусировка и поиск в документе.
            6.0 * (28.0 + ui.spacing().item_spacing.x) + if full_review { 118. } else { 0. }
        } else {
            0.0
        } + 3.0 * 32.0
            + 146.0
            + if expanded { 194.0 } else { 0.0 };
        let room = (ui.available_width() - buttons).max(48.0);
        // Следим только за сменой вкладки и ширины окна, чтобы не мешать ручной прокрутке.
        let key = ui.scope_id().with("visible_tab");
        let current = (window.active_id(), room.round() as i32);
        let reveal = ui.data_mut(|data| {
            let previous = data.get_temp(key);
            data.insert_temp(key, current);
            previous != Some(current)
        });
        ScrollArea::horizontal()
            .id_salt("tabs")
            .max_width(room)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut places = Vec::new();
                let tint = window.tints_panels();
                for tab in window.tabs() {
                    let is_active = window.active_id() == Some(tab.id());
                    let response = tab_button(ui, kit, tab, is_active, tint, output);
                    if reveal && is_active {
                        response.scroll_to_me(None);
                    }
                    response.context_menu(|ui| tab_menu(ui, kit, window, tab, neighbours, output));
                    places.push((tab.id(), response.rect));
                    if is_torn_off(ui, &response) && window.tabs().len() > 1 {
                        output.push(Request::MoveTab(tab.id(), None));
                    } else if response.dragged()
                        && let Some(point) = response.interact_pointer_pos()
                        && let Some(place) = landing(&places, window.tabs(), tab.id(), point.x)
                    {
                        output.push(Request::Move(tab.id(), place));
                    }
                }
            });
        let new = icon_button(ui, Icon::Plus, language.pick("Создать", "New"), true);
        Popup::menu(&new).show(|ui| {
            for kind in DocumentKind::ALL {
                if kind != DocumentKind::Pdf {
                    item(ui, language, &Command::New(kind), false, output);
                }
            }
            templates::menu(ui, language, own, output);
            ui.separator();
            item(ui, language, &Command::Open, false, output);
            files::menu(ui, language, library, output);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let title = language.pick("Меню", "Menu");
            let menu = icon_button(ui, Icon::Dots, title, true);
            Popup::menu(&menu).show(|ui| application_menu(ui, kit, window, library, output));
            let mode = match window.interface {
                ro_shell::Interface::Compact => language.pick("Компактный", "Compact"),
                ro_shell::Interface::Standard => language.pick("Стандартный", "Standard"),
                ro_shell::Interface::Ribbon => language.pick("Вкладочный", "Ribbon"),
            };
            let mode = ui
                .add(
                    egui::Button::new(format!("{mode} ▾"))
                        .frame_when_inactive(false)
                        .min_size(vec2(0., 28.)),
                )
                .on_hover_text(language.pick("Выбор интерфейса", "Choose interface"));
            Popup::menu(&mode).show(|ui| {
                ui.spacing_mut().button_padding = vec2(12.0, 7.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.set_width(194.0);
                ui.add_space(3.0);
                for mode in ro_shell::Interface::ALL {
                    let command = Command::Interface(mode);
                    let title = hint(&command, language, ui.ctx().os().is_mac());
                    let selected = mode == window.interface;
                    let mut button =
                        egui::Button::new(egui::RichText::new(title).color(kit.colors.text))
                            .min_size(vec2(194.0, 34.0))
                            .selected(selected);
                    if selected {
                        button = button.stroke(Stroke::new(1.0, kit.colors.focus));
                    }
                    if ui.add(button).clicked() {
                        output.push(command.into());
                        ui.close();
                    }
                }
                ui.add_space(3.0);
            });
            if window.active_id().is_some() {
                let shown = window.panels.shows(Panel::Inspector);
                let name = if shown {
                    language.pick("Скрыть инспектор", "Hide inspector")
                } else {
                    language.pick("Показать инспектор", "Show inspector")
                };
                if ro_view_kit::toggle_button(ui, Icon::Inspector, name, shown).clicked() {
                    output.push(Command::Toggle(Panel::Inspector).into());
                }
                let shown = crate::side::visible(window.panels, ui.ctx().content_rect().width());
                let name = if shown {
                    language.pick("Скрыть левую панель", "Hide sidebar")
                } else {
                    language.pick("Показать левую панель", "Show sidebar")
                };
                if ro_view_kit::toggle_button(ui, Icon::Outline, name, shown).clicked() {
                    output.push(Command::Toggle(Panel::Outline).into());
                }
                let review = if window.interface == ro_shell::Interface::Ribbon {
                    language.pick("Панель рецензирования", "Review toolbar")
                } else {
                    language.pick("Рецензирование", "Review")
                };
                let active = window.panels.review;
                let button = if full_review {
                    ui.add(ro_view_kit::illustrated(Icon::Rewrite, review).selected(active))
                        .accessible_name(review)
                } else {
                    ro_view_kit::toggle_button(ui, Icon::Rewrite, review, active)
                };
                if button.clicked() {
                    output.push(Command::ReviewTools.into());
                }
                let versions = language.pick("История версий", "Version history");
                if ro_view_kit::toggle_button(ui, Icon::History, versions, window.panels.versions)
                    .clicked()
                {
                    output.push(Command::Versions.into());
                }
                let title = hint(&Command::Focus, language, ui.ctx().os().is_mac());
                if icon_button(ui, Icon::Frame, &title, true).clicked() {
                    output.push(Command::Focus.into());
                }
                let title = with_shortcut(
                    language.pick("Найти в документе", "Find in document"),
                    &Command::Find,
                    ui.ctx().os().is_mac(),
                );
                if icon_button(ui, Icon::Search, &title, true).clicked() {
                    output.push(Command::Find.into());
                }
            }
            let title = hint(&Command::Palette, language, ui.ctx().os().is_mac());
            let palette = if expanded {
                ui.add(
                    egui::Button::new(&title)
                        .frame_when_inactive(false)
                        .min_size(vec2(0.0, 28.0)),
                )
            } else {
                icon_button(ui, Icon::Keyboard, &title, true)
            };
            if palette.clicked() {
                output.push(Command::Palette.into());
            }
        });
    });
}

/// Вкладку отпустили за краем окна.
fn is_torn_off(ui: &Ui, response: &Response) -> bool {
    let window = ui.ctx().content_rect().expand(16.0);
    let point = response.interact_pointer_pos();
    response.drag_stopped() && point.is_some_and(|point| !window.contains(point))
}

fn tab_menu(
    ui: &mut Ui,
    kit: &Kit,
    window: &Window,
    tab: &Tab,
    neighbours: &[Neighbour],
    output: &mut Vec<Request>,
) {
    let (language, id) = (kit.language, tab.id());
    let mut item = |ui: &mut Ui, title: &str, enabled: bool, request: Request| {
        if ui.add_enabled(enabled, egui::Button::new(title)).clicked() {
            output.push(request);
            ui.close();
        }
    };
    let title = language.pick("Закрыть вкладку", "Close tab");
    item(ui, title, true, Request::CloseTab(id));
    ui.separator();
    let title = language.pick("Перенести в новое окно", "Move to a new window");
    let is_split = window.tabs().len() > 1;
    item(ui, title, is_split, Request::MoveTab(id, None));
    if !neighbours.is_empty() {
        ui.menu_button(
            language.pick("Перенести в окно", "Move to window"),
            |ui| {
                for other in neighbours {
                    let request = Request::MoveTab(id, Some(other.id));
                    item(ui, &other.title, true, request);
                }
            },
        );
    }
}

/// Место, на которое перетаскивают вкладку.
fn landing(places: &[(TabId, Rect)], tabs: &[Tab], moving: TabId, x: f32) -> Option<usize> {
    let from = tabs.iter().position(|tab| tab.id() == moving)?;
    let own = places.iter().find(|(id, _)| *id == moving)?.1;
    if x < own.left() - 8.0 && from > 0 {
        Some(from - 1)
    } else if x > own.right() + 8.0 && from + 1 < tabs.len() {
        Some(from + 1)
    } else {
        None
    }
}

fn tab_button(
    ui: &mut Ui,
    kit: &Kit,
    tab: &Tab,
    is_active: bool,
    editor_tint: bool,
    output: &mut Vec<Request>,
) -> Response {
    let (language, colors) = (kit.language, kit.colors);
    let (icon, kind) = kind_look(tab.document.kind());
    let kind = if editor_tint { editor_color(tab) } else { kind };
    let color = if is_active { colors.text } else { colors.weak };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::simple_singleline(tab.name.clone(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(180.0);
    let name = ui.painter().layout_job(job);
    let size = vec2(name.size().x + 62.0, HEIGHT - 2.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let is_dirty = tab.document.is_dirty();
    response.widget_info(|| {
        let state = match is_dirty {
            true => language.pick(", не сохранён", ", not saved"),
            false => "",
        };
        let title = format!("{}{state}", tab.name);
        egui::WidgetInfo::selected(egui::accesskit::Role::Tab, true, is_active, title)
    });
    if response.clicked() {
        output.push(Request::Activate(tab.id()));
    }
    if response.middle_clicked() {
        output.push(Request::CloseTab(tab.id()));
    }
    let painter = ui.painter();
    if is_active {
        painter.rect_filled(rect, 6.0, colors.surface);
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, colors.border),
            StrokeKind::Inside,
        );
        if editor_tint {
            let line = Rect::from_center_size(
                rect.center_bottom() - vec2(0., 1.),
                vec2(rect.width() - 16., 2.),
            );
            painter.rect_filled(line, 1., colors.accent);
        }
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, colors.hover);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(2.0, colors.focus),
            StrokeKind::Inside,
        );
    }
    let mark = Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), vec2(16.0, 16.0));
    match code_language(tab) {
        Some(ro_markdown::CodeLanguage::Plain) => {
            paint_icon(painter, mark, Icon::Text, colors.kind(kind))
        }
        Some(_) => {
            painter.text(
                mark.center(),
                egui::Align2::CENTER_CENTER,
                "<>",
                egui::FontId::monospace(13.0),
                colors.kind(kind),
            );
        }
        None => paint_icon(painter, mark, icon, colors.kind(kind)),
    }
    painter.galley(
        rect.left_center() + vec2(30.0, -name.size().y / 2.0),
        name,
        color,
    );
    let close = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(20.0, 20.0));
    let button = ui.interact(close, response.id.with("close"), Sense::click());
    let title = tr!(language, "Закрыть «{}»", "Close “{}”", tab.name);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &title));
    if button.clicked() {
        output.push(Request::CloseTab(tab.id()));
    }
    let painter = ui.painter();
    if button.hovered() || button.has_focus() {
        painter.rect_filled(close, 5.0, colors.hover);
    }
    // Точка вместо крестика: документ не сохранён.
    if is_dirty && !button.hovered() && !button.has_focus() {
        painter.circle_filled(close.center(), 4.0, colors.warning);
    } else if is_active || response.hovered() || button.hovered() || button.has_focus() {
        paint_icon(painter, close.shrink(4.0), Icon::Close, colors.weak);
    }
    response.on_hover_text(match tab.home() {
        Some(source) => source.path.display().to_string(),
        None => language
            .pick("Ещё не сохранён в файл", "Not saved to a file yet")
            .to_owned(),
    })
}

/// Строка меню с сочетанием клавиш справа.
pub fn item(
    ui: &mut Ui,
    language: Language,
    command: &Command,
    is_on: bool,
    output: &mut Vec<Request>,
) {
    let entry = catalog().iter().find(|entry| entry.command == *command);
    if let Some(entry) = entry {
        menu_item(ui, language, entry, true, is_on, output);
    }
}

fn menu_item(
    ui: &mut Ui,
    language: Language,
    entry: &Entry,
    enabled: bool,
    is_on: bool,
    output: &mut Vec<Request>,
) {
    let is_mac = ui.ctx().os().is_mac();
    let keys = entry.keys.map(|keys| keys.label(is_mac));
    let mut button =
        ro_view_kit::illustrated(symbol::command(&entry.command), entry.title.get(language))
            .selected(is_on);
    if let Some(keys) = keys {
        button = button.shortcut_text(keys);
    }
    if ui.add_enabled(enabled, button).clicked() {
        output.push(entry.command.clone().into());
        ui.close();
    }
}

fn application_menu(
    ui: &mut Ui,
    kit: &Kit,
    window: &Window,
    library: &Library,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    item(ui, language, &Command::Palette, false, output);
    files::menu(ui, language, library, output);
    if let Some(source) = window.active().and_then(|tab| tab.source.as_ref()) {
        files::favorite_item(ui, language, &source.path, library, output);
    }
    let document = window.active().map(|tab| &tab.document);
    let group = |ui: &mut Ui, commands: &[Command], output: &mut Vec<Request>| {
        for command in commands {
            let entry = catalog().iter().find(|entry| entry.command == *command);
            if let Some(entry) = entry {
                let enabled = command.is_available(document);
                menu_item(ui, language, entry, enabled, false, output);
            }
        }
        ui.separator();
    };
    group(
        ui,
        &[
            Command::Open,
            Command::Save,
            Command::SaveAs,
            Command::SaveAsTemplate,
            Command::Close,
            Command::NewWindow,
            Command::MoveTab,
            Command::CloseWindow,
        ],
        output,
    );
    ui.menu_button(language.pick("Экспорт", "Export"), |ui| {
        for format in [
            ExportFormat::Pdf,
            ExportFormat::FlatPdf,
            ExportFormat::Archive,
            ExportFormat::Images,
            ExportFormat::Jpeg,
            ExportFormat::Txt,
            ExportFormat::Annotations,
            ExportFormat::Web,
            ExportFormat::Word,
            ExportFormat::Excel,
            ExportFormat::ExcelTable,
            ExportFormat::PowerPoint,
            ExportFormat::PowerPointText,
            ExportFormat::Rtf,
            ExportFormat::OpenDocument,
            ExportFormat::Binary,
            ExportFormat::Legacy,
            ExportFormat::Original,
            ExportFormat::Csv,
            ExportFormat::Tsv,
        ] {
            let command = Command::Export(format);
            let entry = catalog().iter().find(|entry| entry.command == command);
            if let Some(entry) = entry {
                let enabled = command.is_available(document);
                menu_item(ui, language, entry, enabled, false, output);
            }
        }
    });
    let about = [
        Command::Print,
        Command::Properties,
        Command::Versions,
        Command::Password,
        Command::Coedit,
        Command::JoinCoediting,
    ];
    group(ui, &about, output);
    group(
        ui,
        &[
            Command::Find,
            Command::Spelling,
            Command::WordCount,
            Command::FollowName,
            Command::ShowPages,
            Command::StartShow,
            Command::StartShowHere,
            Command::StartPresenter,
            Command::Rehearse,
            Command::RecordShow,
            Command::SetUpShow,
            Command::SortSlides,
            Command::EditMaster,
        ],
        output,
    );
    for panel in [Panel::Outline, Panel::Inspector, Panel::Assistant] {
        let is_on = window.panels.shows(panel);
        item(ui, language, &Command::Toggle(panel), is_on, output);
    }
    let macros = Command::Toggle(Panel::Macros);
    if macros.is_available(document) {
        let is_on = window.panels.shows(Panel::Macros);
        item(ui, language, &macros, is_on, output);
        let is_on = window.is_recording;
        item(ui, language, &Command::RecordMacro, is_on, output);
    }
    item(ui, language, &Command::Focus, window.panels.focus, output);
    item(
        ui,
        language,
        &Command::ShareWithAgents,
        window.is_shared,
        output,
    );
    if Command::FormattingMarks.is_available(document) {
        item(
            ui,
            language,
            &Command::FormattingMarks,
            window.formatting_marks,
            output,
        );
    }
    let is_on = window.marks_mistakes;
    item(ui, language, &Command::MarkMistakes, is_on, output);
    ui.separator();
    ui.menu_button(language.pick("Тема", "Theme"), |ui| {
        for theme in Theme::ALL {
            let is_on = window.theme == theme;
            item(ui, language, &Command::Theme(theme), is_on, output);
        }
        ui.separator();
        let label = hint(&Command::EditorTint, language, ui.ctx().os().is_mac());
        let mut enabled = window.editor_tint;
        let tint =
            ro_view_kit::menu_checkbox(ui, &mut enabled, label).on_hover_text(language.pick(
                "Цвет панелей зависит от активной вкладки. В контрастной теме цвета не меняются.",
                "Panels follow the active tab. High contrast keeps its own colors.",
            ));
        if tint.changed() {
            output.push(Command::EditorTint.into());
        }
    });
    ui.menu_button(language.pick("Язык", "Language"), |ui| {
        for choice in Language::ALL {
            let is_on = language == choice;
            item(ui, language, &Command::Language(choice), is_on, output);
        }
    });
    ui.separator();
    item(ui, language, &Command::ReviewSettings, false, output);
    item(ui, language, &Command::Updates, false, output);
    item(ui, language, &Command::Quit, false, output);
}

#[test]
fn menu_item_keeps_caption_shortcut_and_single_action() {
    use egui::{Key, Modifiers};
    use ro_stage::{Stage, click, key};
    let entry = catalog()
        .iter()
        .find(|e| e.command == Command::Copy)
        .unwrap();
    for lang in Language::ALL {
        let mut stage = Stage::new(280., 92.);
        ro_view_kit::apply(&stage.ctx, &ro_view_kit::Colors::dark());
        let keys = entry.keys.unwrap().label(stage.ctx.os().is_mac());
        let draw = |stage: &mut Stage, events, enabled| {
            let mut out = Vec::new();
            stage.frame(events, |ui| {
                menu_item(ui, lang, entry, enabled, false, &mut out)
            });
            out
        };
        draw(&mut stage, vec![], true);
        let label = stage.find(entry.title.get(lang)).unwrap();
        let shortcut = stage.find(&keys).unwrap();
        assert!(label.right() < shortcut.left());
        let icon = label.left_center() - vec2(14., 0.);
        for point in [icon, label.center()] {
            let out = draw(&mut stage, click(point.x, point.y), true);
            assert!(matches!(out.as_slice(), [Request::Command(Command::Copy)]));
        }
        draw(&mut stage, key(Key::Tab, Modifiers::NONE), true);
        let out = draw(&mut stage, key(Key::Enter, Modifiers::NONE), true);
        assert!(matches!(out.as_slice(), [Request::Command(Command::Copy)]));
        draw(&mut stage, vec![], false);
        assert!(draw(&mut stage, click(icon.x, icon.y), false).is_empty());
    }
}
