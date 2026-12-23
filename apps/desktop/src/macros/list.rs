//! Список модулей с процедурами.

use egui::{Key, RichText, Ui};
use ro_basic::{Procedure, ProcedureKind};
use ro_i18n::{Language, tr};
use ro_macros::{Module, ModuleKind, Project};
use ro_view_kit::{Icon, Kit, icon_button};

use super::outline::Part;
use super::{KINDS, Place, Wish, lines};

/// Что показывает список.
pub(super) struct List<'a> {
    pub kit: &'a Kit,
    pub project: &'a Project,
    /// В порядке модулей проекта.
    pub parts: &'a [Part],
    pub place: &'a Place,
    pub can_edit: bool,
}

impl List<'_> {
    pub fn show(&self, ui: &mut Ui, renaming: &mut Option<(String, String)>) -> Vec<Wish> {
        let language = self.kit.language;
        let mut wishes = Vec::new();
        for kind in KINDS {
            let modules = self.project.modules.iter().zip(self.parts);
            let modules: Vec<_> = modules.filter(|(module, _)| module.kind == kind).collect();
            if modules.is_empty() {
                continue;
            }
            ui.label(RichText::new(kind.name().get(language)).weak().small());
            for (module, part) in modules {
                match renaming.as_mut().filter(|(own, _)| *own == module.name) {
                    Some((_, name)) => {
                        if let Some(end) = rename(ui, language, name) {
                            if end && *name != module.name {
                                wishes.push(Wish::Rename(module.name.clone(), name.clone()));
                            }
                            *renaming = None;
                        }
                    }
                    None => self.module(ui, module, part, renaming, &mut wishes),
                }
            }
            ui.add_space(4.0);
        }
        if !self.project.references.is_empty() {
            let title = language.pick("Ссылки", "References");
            let is_chosen = *self.place == Place::References;
            if ui.selectable_label(is_chosen, title).clicked() {
                wishes.push(Wish::Show(Place::References, None));
            }
        }
        wishes
    }

    fn module(
        &self,
        ui: &mut Ui,
        module: &Module,
        part: &Part,
        renaming: &mut Option<(String, String)>,
        wishes: &mut Vec<Wish>,
    ) {
        let language = self.kit.language;
        let is_chosen = matches!(self.place, Place::Module(name) if *name == module.name);
        let own = Place::Module(module.name.clone());
        let mut title = RichText::new(&module.name);
        if part.problem.is_some() {
            title = title.color(self.kit.colors.error);
        }
        let label = ui.selectable_label(is_chosen, title);
        let hint = match module.description.is_empty() {
            true => lines(module.lines(), language),
            false => module.description.clone(),
        };
        let label = label.on_hover_text(hint);
        if label.clicked() {
            wishes.push(Wish::Show(own.clone(), None));
        }
        // Модули документа и форм живут вместе с ними.
        if self.can_edit && matches!(module.kind, ModuleKind::Procedural | ModuleKind::Class) {
            label.context_menu(|ui| {
                if ui
                    .button(language.pick("Переименовать", "Rename"))
                    .clicked()
                {
                    *renaming = Some((module.name.clone(), module.name.clone()));
                }
                if ui.button(language.pick("Удалить", "Delete")).clicked() {
                    wishes.push(Wish::Delete(module.name.clone()));
                }
            });
            if label.has_focus() && ui.input(|input| input.key_pressed(Key::F2)) {
                *renaming = Some((module.name.clone(), module.name.clone()));
            }
        }
        if !is_chosen {
            return;
        }
        // Процедуры видны только у открытого модуля.
        for procedure in &part.procedures {
            ui.indent((&module.name, procedure.first), |ui| {
                ui.horizontal(|ui| {
                    if can_run(module.kind, procedure) {
                        let name = &procedure.name;
                        let title = tr!(language, "Запустить {name}", "Run {name}");
                        if icon_button(ui, Icon::Play, &title, true).clicked() {
                            wishes.push(Wish::Run(module.name.clone(), name.clone(), false));
                        }
                    }
                    let title = RichText::new(title_of(procedure)).weak();
                    let label = ui.selectable_label(false, title);
                    if label.clicked() {
                        wishes.push(Wish::Show(own.clone(), Some(procedure.first)));
                    }
                    if can_run(module.kind, procedure) {
                        label.context_menu(|ui| {
                            let title = language.pick("Выполнить по шагам", "Run step by step");
                            if ui.button(title).clicked() {
                                let name = procedure.name.clone();
                                wishes.push(Wish::Run(module.name.clone(), name, true));
                            }
                        });
                    }
                });
            });
        }
    }
}

/// Поле с новым именем. `true` — имя готово, `false` — передумали.
fn rename(ui: &mut Ui, language: Language, name: &mut String) -> Option<bool> {
    let field = ro_view_kit::singleline(name)
        .char_limit(31)
        .desired_width(f32::INFINITY)
        .hint_text(language.pick("Имя модуля", "Module name"));
    let response = ui.add(field);
    if response.lost_focus() {
        return Some(!ui.input(|input| input.key_pressed(Key::Escape)));
    }
    if !response.has_focus() {
        response.request_focus();
    }
    None
}

/// Из списка запускается то же, что в окне «Макросы» Office: процедуры без
/// параметров. Коду класса нужен созданный объект, форме — её окно.
pub(super) fn can_run(kind: ModuleKind, procedure: &Procedure) -> bool {
    let is_place = matches!(kind, ModuleKind::Procedural | ModuleKind::Document);
    is_place && procedure.kind == ProcedureKind::Sub && !procedure.has_parameters
}

fn title_of(procedure: &Procedure) -> String {
    let name = &procedure.name;
    match procedure.kind {
        ProcedureKind::Sub | ProcedureKind::Function => name.clone(),
        ProcedureKind::Get => format!("{name} (Get)"),
        ProcedureKind::Let => format!("{name} (Let)"),
        ProcedureKind::Set => format!("{name} (Set)"),
    }
}
