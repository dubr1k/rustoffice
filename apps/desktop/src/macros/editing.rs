//! Правка кода человеком: просьбы панели и их выполнение.

use egui::Context;
use ro_commands::{Edit, edit_macros};
use ro_i18n::Localize;
use ro_session::MergeKey;
use ro_shell::TabId;

use super::{Macros, Place};
use crate::app::App;

/// Правка проекта VBA из панели.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeEdit {
    pub tab: TabId,
    pub edit: Edit,
    pub key: Option<MergeKey>,
}

impl Macros {
    /// Набранное, которому пора в документ. Вызывается и тогда, когда панели
    /// на экране нет.
    pub fn typed(&self, ctx: &Context) -> Vec<CodeEdit> {
        let now = ctx.input(|input| input.time);
        let focused = ctx.memory(|memory| memory.focused());
        if let Some(wait) = self.drafts.wait(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        self.drafts.ready(focused, now)
    }

    /// Есть ли код, который документ не принял.
    pub fn has_refused(&self, tab: TabId) -> bool {
        self.drafts.has_refused(tab)
    }

    fn accepted(&mut self, change: &CodeEdit, is_new: bool) {
        let tab = change.tab;
        match &change.edit {
            Edit::SetMacro { module, .. } => {
                self.drafts.drop_module(tab, module);
                if is_new {
                    self.place = Place::Module(module.clone());
                }
            }
            Edit::RenameMacro { module, name } => {
                self.drafts.rename(tab, module, name);
                self.stops.rename(tab, module, name);
                if self.place == Place::Module(module.clone()) {
                    self.place = Place::Module(name.clone());
                }
            }
            Edit::DeleteMacro { module } if module == "*" => {
                self.drafts.forget(tab);
                self.stops.forget(tab);
            }
            Edit::DeleteMacro { module } => {
                self.drafts.drop_module(tab, module);
                self.stops.drop_module(tab, module);
            }
            _ => {}
        }
    }
}

impl App {
    /// Меняет код документа. Разрешение на запуск при этом сохраняется: код
    /// набрал тот, кто его дал. Правки агентов идут другим путём.
    pub(crate) fn change_code(&mut self, change: &CodeEdit) {
        let language = self.window.language;
        if self.coediting.is_guest(change.tab) {
            if let Edit::SetMacro { module, .. } = &change.edit {
                self.macros.drafts.refuse(change.tab, module);
            }
            return self.complain(language.pick(
                "код макросов в общем документе меняет только ведущий",
                "only the host can change the macro code of a shared document",
            ));
        }
        let Some(tab) = self.window.tab_mut(change.tab) else {
            return;
        };
        let before = tab.document.macros().cloned();
        match edit_macros(&mut tab.document, &change.edit, change.key) {
            Ok(()) => {
                let is_new = match &change.edit {
                    Edit::SetMacro { module, .. } => {
                        let own = before.as_ref().and_then(|own| own.module(module));
                        own.is_none()
                    }
                    _ => false,
                };
                if let Some(after) = tab.document.macros() {
                    self.macros
                        .trust
                        .inherit(change.tab, before.as_ref(), after);
                }
                self.macros.accepted(change, is_new);
            }
            Err(error) => {
                if let Edit::SetMacro { module, .. } = &change.edit {
                    self.macros.drafts.refuse(change.tab, module);
                }
                self.complain(&error.localize(language));
            }
        }
    }
}
