//! Процедуры и ошибки модулей. Пересчитываются, когда меняется проект.

use std::collections::BTreeSet;
use std::sync::Arc;

use ro_basic::{Problem, Procedure, Program};
use ro_macros::{Module, Project};

pub(super) struct Outline {
    project: Arc<Project>,
    /// В порядке модулей проекта.
    pub parts: Vec<Part>,
}

#[derive(Clone)]
pub(super) struct Part {
    pub procedures: Vec<Procedure>,
    /// Строки, на которых можно остановиться.
    pub lines: BTreeSet<usize>,
    /// Первая ошибка в записи кода.
    pub problem: Option<Problem>,
}

impl Outline {
    pub fn is_of(&self, project: &Arc<Project>) -> bool {
        Arc::ptr_eq(&self.project, project)
    }

    /// Разбор модулей. Неизменённые берутся из прежнего.
    pub fn new(project: &Arc<Project>, before: Option<&Self>) -> Self {
        let before = before.filter(|own| own.project.constants == project.constants);
        let known = |module: &Module| {
            let own = before?;
            let mut all = own.project.modules.iter().zip(&own.parts);
            let found = all.find(|(old, _)| old.name == module.name && old.code == module.code);
            found.map(|(_, part)| part.clone())
        };
        let parts = project.modules.iter().map(|module| {
            known(module).unwrap_or_else(|| {
                let lines = Program::lines(&module.code, &project.constants);
                Part {
                    procedures: ro_basic::procedures(&module.code),
                    problem: lines.as_ref().err().cloned(),
                    lines: lines.unwrap_or_default(),
                }
            })
        });
        Self {
            parts: parts.collect(),
            project: Arc::clone(project),
        }
    }

    pub fn part(&self, module: &str) -> Option<&Part> {
        let mut all = self.project.modules.iter().zip(&self.parts);
        all.find(|(own, _)| own.name == module)
            .map(|(_, part)| part)
    }
}
