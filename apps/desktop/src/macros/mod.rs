//! Панель «Код VBA»: модули, формы и ссылки проекта. Здесь код пишут и меняют.
//! Запуск начинает только человек, и только отсюда.

mod debugger;
mod desk;
mod drafts;
mod editing;
mod events;
mod form;
mod grammar;
mod list;
mod live;
mod outline;
mod recorder;
mod references;
mod running;
mod stops;
mod windows;

use std::sync::Arc;

use egui::{Align, Context, Id, Key, Layout, Modifiers, Panel as Side, RichText, ScrollArea, Ui};
use ro_code_view::{CodeView, Marks};
use ro_commands::Edit;
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Localize, tr};
use ro_macros::{Module, ModuleKind, Project};
use ro_shell::TabId;
use ro_view_kit::Kit;

use drafts::Drafts;
pub(crate) use editing::CodeEdit;
pub(crate) use events::After;
use grammar::GRAMMAR;
use outline::Outline;
pub(crate) use running::{Failed, Launch};
use stops::Stops;

/// Что выбрано в списке.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Nothing,
    Module(String),
    References,
}

/// Состояние панели. Живёт, пока открыто окно.
#[derive(Default)]
pub struct Macros {
    tab: Option<TabId>,
    place: Place,
    /// Вместо кода показан вид формы.
    shows_form: bool,
    outline: Option<Outline>,
    view: CodeView,
    drafts: Drafts,
    stops: Stops,
    /// Поле с кодом, которое показано.
    field: Option<Id>,
    /// Клавиша отладки, нажатая в поле с кодом.
    pressed: Option<Pressed>,
    /// Модуль, которому набирают новое имя, и набранное.
    renaming: Option<(String, String)>,
    running: Option<running::Running>,
    trust: running::Trust,
    events: events::Events,
    /// Записи, которые идут сейчас: по одной на вкладку.
    recording: Vec<(TabId, ro_automation::Recorder)>,
    /// Строки `Debug.Print` последнего запуска и сколько их пропущено.
    output: Option<(TabId, Vec<String>, usize)>,
}

/// Что вкладка уносит в другое окно.
pub struct Kept {
    trusted: Vec<Arc<Project>>,
    known: Option<events::Known>,
}

/// Клавиши отладки, как в редакторе Office.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pressed {
    Run,
    Step,
    Mark,
}

/// Что случилось в панели за кадр.
pub struct Shown {
    pub is_open: bool,
    pub launch: Option<Launch>,
    pub edits: Vec<CodeEdit>,
}

/// Чего хочет пользователь в списке.
enum Wish {
    /// Место и строка, к которой прокрутить.
    Show(Place, Option<usize>),
    /// Модуль, процедура и выполнять ли её по шагам.
    Run(String, String, bool),
    /// Модуль и его новое имя.
    Rename(String, String),
    Delete(String),
}

/// Бывают ли в таком документе макросы.
pub fn fits(document: &OpenDocument) -> bool {
    !matches!(
        document.kind(),
        DocumentKind::Markdown | DocumentKind::Latex | DocumentKind::Pdf
    )
}

impl Macros {
    /// Рисует панель.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        tab: TabId,
        document: &OpenDocument,
    ) -> Shown {
        let mut output = Shown {
            is_open: true,
            launch: None,
            edits: Vec::new(),
        };
        let Some(project) = document.macros() else {
            self.outline = None;
            self.renaming = None;
            output.is_open = self.heading(ui, kit, None, &mut output.edits, tab);
            blank(ui, kit.language);
            return output;
        };
        self.prepare(tab, project);
        output.is_open = self.heading(ui, kit, Some(project), &mut output.edits, tab);
        if project.is_damaged && project.modules.is_empty() {
            let text = kit.language.pick(
                "Проект повреждён, прочитать его не удалось. В файле он останется без изменений.",
                "The project is damaged and could not be read. It stays unchanged in the file.",
            );
            ui.label(RichText::new(text).color(kit.colors.warning));
            return output;
        }
        self.modules(ui, kit, tab, project, &mut output);
        self.printed(ui, kit.language, tab);
        self.field = None;
        let shown = egui::CentralPanel::no_frame();
        let shown = shown.show(ui, |ui| self.content(ui, kit, tab, project));
        output.launch = output.launch.or(shown.inner);
        output
    }

    /// Список модулей слева.
    fn modules(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        tab: TabId,
        project: &Project,
        output: &mut Shown,
    ) {
        let shown = Side::left("macros-list")
            .resizable(true)
            .default_size(210.0)
            .size_range(140.0..=360.0)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let area = ScrollArea::vertical().auto_shrink([false, false]);
                let list = list::List {
                    kit,
                    project,
                    parts: self.outline.as_ref().map_or(&[], |own| &own.parts),
                    place: &self.place,
                    can_edit: project.check_editable().is_ok(),
                };
                area.show(ui, |ui| list.show(ui, &mut self.renaming)).inner
            });
        for wish in shown.inner {
            let edit = match wish {
                Wish::Show(place, line) => {
                    self.place = place;
                    self.shows_form &= line.is_none();
                    if let Some(line) = line {
                        self.view.reveal(line);
                    }
                    continue;
                }
                Wish::Run(module, procedure, is_stepped) => {
                    output.launch = Some(Launch {
                        tab,
                        module,
                        procedure,
                        is_stepped,
                    });
                    continue;
                }
                Wish::Rename(module, name) => Edit::RenameMacro { module, name },
                Wish::Delete(module) => Edit::DeleteMacro { module },
            };
            output.edits.push(CodeEdit {
                tab,
                edit,
                key: None,
            });
        }
    }

    /// Забирает клавиши отладки, пока ввод в коде. Вне кода F5 начинает показ
    /// слайдов.
    pub fn take_keys(&mut self, ctx: &Context) {
        let focused = ctx.memory(|memory| memory.focused());
        if focused.is_none() || focused != self.field {
            return;
        }
        self.pressed = ctx.input_mut(|input| {
            let keys = [
                (Key::F5, Pressed::Run),
                (Key::F8, Pressed::Step),
                (Key::F9, Pressed::Mark),
            ];
            let mut keys = keys.into_iter();
            let own = keys.find(|(key, _)| input.consume_key(Modifiers::NONE, *key));
            own.map(|(_, own)| own)
        });
    }

    /// Работает ли сейчас макрос этого окна.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Код отвечает на событие, и человек этого ещё не заметил.
    pub fn is_quiet(&self) -> bool {
        self.running.as_ref().is_some_and(|own| own.is_quiet())
    }

    /// Вкладка переходит в другое окно.
    pub fn release(&mut self, tab: TabId) -> Kept {
        let kept = Kept {
            trusted: self.trust.release(tab),
            known: self.events.release(tab),
        };
        self.forget(tab);
        kept
    }

    pub fn accept(&mut self, tab: TabId, kept: Kept) {
        for project in &kept.trusted {
            self.trust.add(tab, project);
        }
        if let Some(known) = kept.known {
            self.events.accept(tab, known);
        }
    }

    /// Вкладку закрыли: разрешение и вывод больше не нужны.
    pub fn forget(&mut self, tab: TabId) {
        self.trust.forget(tab);
        self.events.forget(tab);
        self.drafts.forget(tab);
        self.stops.forget(tab);
        self.recording.retain(|(id, _)| *id != tab);
        self.output.take_if(|(id, ..)| *id == tab);
    }

    fn keep_output(&mut self, tab: TabId, (lines, dropped): (Vec<String>, usize)) {
        self.output = (!lines.is_empty()).then_some((tab, lines, dropped));
    }

    /// Показывает строку, на которой остановился макрос.
    fn point(&mut self, module: String, line: usize) {
        self.place = Place::Module(module);
        self.shows_form = false;
        self.view.reveal(line);
    }

    /// Вывод `Debug.Print` под кодом.
    fn printed(&mut self, ui: &mut Ui, language: Language, tab: TabId) {
        let Some((_, lines, dropped)) = self.output.as_ref().filter(|(id, ..)| *id == tab) else {
            return;
        };
        let height = ui.available_height();
        let below = Side::bottom("macros-output")
            .resizable(true)
            .default_size(height * 0.3)
            .size_range(48.0..=(height - 60.0).max(49.0))
            .frame(egui::Frame::NONE);
        let is_closed = below.show(ui, |ui| {
            let mut is_closed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(language.pick("Вывод", "Output")).strong());
                if *dropped > 0 {
                    let text = tr!(
                        language,
                        "пропущено строк: {dropped}",
                        "lines skipped: {dropped}"
                    );
                    ui.label(RichText::new(text).weak());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let title = language.pick("Убрать вывод", "Clear the output");
                    let icon = ro_view_kit::Icon::Close;
                    is_closed = ro_view_kit::icon_button(ui, icon, title, true).clicked();
                });
            });
            let area = ScrollArea::both().auto_shrink([false, false]);
            let row = ui.text_style_height(&egui::TextStyle::Monospace);
            area.show_rows(ui, row, lines.len(), |ui, range| {
                for line in &lines[range] {
                    let text = RichText::new(line).monospace();
                    ui.add(egui::Label::new(text).extend());
                }
            });
            is_closed
        });
        if is_closed.inner {
            self.output = None;
        }
    }

    fn prepare(&mut self, tab: TabId, project: &Arc<Project>) {
        if !self.outline.as_ref().is_some_and(|own| own.is_of(project)) {
            self.outline = Some(Outline::new(project, self.outline.as_ref()));
        }
        let is_known = match &self.place {
            Place::Module(name) => project.module(name).is_some(),
            Place::References => true,
            Place::Nothing => false,
        };
        if self.tab != Some(tab) || !is_known {
            self.tab = Some(tab);
            self.shows_form = false;
            self.renaming = None;
            // Сначала то, где есть код.
            let modules = &project.modules;
            let first = modules.iter().find(|module| module.has_code());
            let first = first.or(modules.first());
            self.place = first.map_or(Place::References, |own| Place::Module(own.name.clone()));
        }
    }

    fn heading(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        project: Option<&Project>,
        edits: &mut Vec<CodeEdit>,
        tab: TabId,
    ) -> bool {
        let language = kit.language;
        let mut is_open = true;
        ui.horizontal(|ui| {
            ui.label(RichText::new(language.pick("Код VBA", "VBA code")).strong());
            let can_edit = project.is_none_or(|own| own.check_editable().is_ok());
            ui.add_enabled_ui(can_edit, |ui| {
                let edit = manage(ui, language, project);
                edits.extend(edit.map(|edit| CodeEdit {
                    tab,
                    edit,
                    key: None,
                }));
            });
            if project.is_some() {
                ui.menu_button(language.pick("Вид кода", "Code view"), |ui| {
                    crate::toolbar::code::options(ui, kit);
                    if ui
                        .button(language.pick("Развернуть всё", "Expand all"))
                        .clicked()
                    {
                        self.view.unfold_all();
                        ui.close();
                    }
                });
            }
            let weak = |text: String| egui::Label::new(RichText::new(text).weak()).truncate();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let title = language.pick("Закрыть", "Close");
                if ro_view_kit::icon_button(ui, ro_view_kit::Icon::Close, title, true).clicked() {
                    is_open = false;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(project) = project {
                        ui.add(weak(note(project, language)));
                    }
                });
            });
        });
        ui.separator();
        is_open
    }

    fn content(&mut self, ui: &mut Ui, kit: &Kit, tab: TabId, project: &Project) -> Option<Launch> {
        let language = kit.language;
        let name = match &self.place {
            Place::Module(name) => name.clone(),
            Place::References => {
                references::show(ui, language, project);
                return None;
            }
            Place::Nothing => return None,
        };
        let module = project.module(&name)?;
        let form = module.form.as_ref();
        let mut is_wanted = false;
        if form.is_some() {
            ui.horizontal(|ui| {
                let code = language.pick("Код", "Code");
                ui.selectable_value(&mut self.shows_form, false, code);
                let look = language.pick("Вид формы", "Form");
                ui.selectable_value(&mut self.shows_form, true, look);
                let show = language.pick("Показать форму", "Show the form");
                is_wanted = ui.button(show).clicked();
            });
        }
        if is_wanted {
            return Some(Launch {
                tab,
                module: name,
                procedure: "Show".to_owned(),
                is_stepped: false,
            });
        }
        if module.is_damaged {
            let text = language.pick(
                "Код модуля повреждён, показана уцелевшая часть.",
                "The module code is damaged; the part that survived is shown.",
            );
            ui.label(RichText::new(text).color(kit.colors.warning));
        }
        if let Some(form) = form.filter(|_| self.shows_form) {
            form::show(ui, kit, form);
            return None;
        }
        self.code(ui, kit, tab, (project, module))
    }

    /// Код модуля. Если проект можно менять, набранное копится в черновике.
    fn code(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        tab: TabId,
        (project, module): (&Project, &Module),
    ) -> Option<Launch> {
        let draft = self.drafts.text(tab, &module.name);
        // Ошибка найдена в прежнем тексте, на набранном она указала бы мимо.
        let part = self.outline.as_ref().and_then(|own| own.part(&module.name));
        let problem = part.and_then(|own| own.problem.clone());
        let problem = problem.filter(|_| draft.is_none());
        let line = problem.as_ref().map(|own| own.line);
        let below = Side::bottom("macros-problem")
            .exact_size(ui.text_style_height(&egui::TextStyle::Body) + 6.0)
            .frame(egui::Frame::NONE);
        let is_clicked = below.show(ui, |ui| {
            let Some(problem) = &problem else {
                return false;
            };
            let (line, text) = (problem.line, problem.localize(kit.language));
            let text = tr!(kit.language, "Строка {line}: {text}", "Line {line}: {text}");
            let label = RichText::new(text).color(kit.colors.error);
            ui.add(egui::Link::new(label)).clicked()
        });
        if let Some(line) = line.filter(|_| is_clicked.inner) {
            self.view.reveal(line);
        }
        let id = Id::unique(("macros", tab.value(), &module.name));
        self.field = Some(id);
        let stops = self.stops.of(tab, &module.name);
        let marks = Marks {
            wrong: line,
            stops: &stops,
            current: None,
        };
        let mut text = draft.unwrap_or(&module.code).to_owned();
        let shown = match project.check_editable().is_ok() {
            true => self.view.edit(ui, kit, id, &mut text, &GRAMMAR, &marks),
            false => self.view.show(ui, kit, id, &text, &GRAMMAR, &marks),
        };
        if shown.response.gained_focus() {
            self.drafts.begin();
        }
        if shown.response.changed() {
            let before = self.drafts.text(tab, &module.name);
            let before = before.unwrap_or(&module.code);
            self.stops.follow(tab, &module.name, before, &text);
            let now = ui.input(|input| input.time);
            let place = (tab, module.name.as_str());
            self.drafts.put(place, id, text.clone(), now);
        }
        let pressed = self.pressed.take();
        let line = self.view.line();
        let marked = match pressed {
            Some(Pressed::Mark) => line,
            _ => shown.margin,
        };
        if let Some(line) = marked {
            // У недописанного кода строк ещё нет.
            let part = self.outline.as_ref().and_then(|own| own.part(&module.name));
            let lines = part.map(|own| &own.lines);
            let lines = lines.filter(|_| self.drafts.text(tab, &module.name).is_none());
            self.stops.toggle(tab, &module.name, line, lines);
        }
        let is_stepped = match pressed? {
            Pressed::Run => false,
            Pressed::Step => true,
            Pressed::Mark => return None,
        };
        let line = line?;
        let mut all = ro_basic::procedures(&text).into_iter();
        let own = all.find(|own| (own.first..=own.last).contains(&line))?;
        list::can_run(module.kind, &own).then(|| Launch {
            tab,
            module: module.name.clone(),
            procedure: own.name,
            is_stepped,
        })
    }
}

/// Документ без макросов.
fn blank(ui: &mut Ui, language: Language) {
    let text = language.pick(
        "В документе нет макросов. Добавьте модуль и напишите код. Документ с макросами сохраняется в файл с расширением docm, xlsm или pptm.",
        "The document has no macros. Add a module and write the code. A document with macros is saved as docm, xlsm or pptm.",
    );
    ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
}

/// Меню проекта: новый модуль и удаление всех макросов.
fn manage(ui: &mut Ui, language: Language, project: Option<&Project>) -> Option<Edit> {
    let mut edit = None;
    ui.menu_button(language.pick("Добавить", "Add"), |ui| {
        for (kind, title) in [
            (ModuleKind::Procedural, language.pick("Модуль", "Module")),
            (
                ModuleKind::Class,
                language.pick("Модуль класса", "Class module"),
            ),
        ] {
            if ui.button(title).clicked() {
                let empty = Project::default();
                edit = Some(Edit::SetMacro {
                    module: project.unwrap_or(&empty).free_name(kind),
                    code: "Option Explicit\n\n".to_owned(),
                    lines: None,
                    kind: Some(kind.id().to_owned()),
                });
            }
        }
    });
    if project.is_some() {
        ui.menu_button(language.pick("Удалить", "Delete"), |ui| {
            let title = language.pick("Все макросы документа", "All macros of the document");
            if ui.button(title).clicked() {
                edit = Some(Edit::DeleteMacro {
                    module: "*".to_owned(),
                });
            }
        });
    }
    edit
}

/// Название проекта и что с ним можно делать.
fn note(project: &Project, language: Language) -> String {
    let name = &project.name;
    let mut text = match name.is_empty() {
        true => String::new(),
        false => format!("{name}. "),
    };
    text += language.pick(
        "Код работает, только когда вы его запускаете.",
        "The code runs only when you start it.",
    );
    if project.protection.is_closed() {
        text += language.pick(
            " Автор закрыл проект от правки.",
            " The author locked the project for editing.",
        );
    }
    text
}

/// Строк в модуле, словами.
fn lines(count: usize, language: Language) -> String {
    tr!(language, "Строк: {count}", "Lines: {count}")
}

/// Порядок групп в списке, как в редакторе Office.
const KINDS: [ModuleKind; 4] = [
    ModuleKind::Document,
    ModuleKind::Form,
    ModuleKind::Procedural,
    ModuleKind::Class,
];
