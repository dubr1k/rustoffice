//! Новый проект: такой Office создаёт при первом макросе.

use std::sync::Arc;

use crate::{Module, ModuleKind, Project, Reference, ReferenceKind};

/// Программа, для документа которой создаётся проект.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Word,
    Excel,
    PowerPoint,
}

impl Program {
    /// Имя проекта, модуль документа и класс этого модуля.
    fn parts(self) -> (&'static str, Option<(&'static str, &'static str)>) {
        match self {
            Self::Word => (
                "Project",
                Some(("ThisDocument", "0{00020906-0000-0000-C000-000000000046}")),
            ),
            Self::Excel => (
                "VBAProject",
                Some(("ThisWorkbook", "0{00020819-0000-0000-C000-000000000046}")),
            ),
            // У презентации своего модуля нет.
            Self::PowerPoint => ("VBAProject", None),
        }
    }
}

impl Project {
    pub fn blank(program: Program) -> Self {
        let (name, own) = program.parts();
        let modules = own.into_iter().map(|(name, class)| Module {
            name: name.to_owned(),
            kind: ModuleKind::Document,
            header: format!(
                "Attribute VB_Name = \"{name}\"\n\
                 Attribute VB_Base = \"{class}\"\n\
                 Attribute VB_GlobalNameSpace = False\n\
                 Attribute VB_Creatable = False\n\
                 Attribute VB_PredeclaredId = True\n\
                 Attribute VB_Exposed = True\n\
                 Attribute VB_TemplateDerived = False\n\
                 Attribute VB_Customizable = True\n"
            ),
            ..Module::default()
        });
        Self {
            name: name.to_owned(),
            modules: modules.collect(),
            references: vec![
                library("stdole", "OLE Automation", "2.0"),
                library("Office", "Microsoft Office 16.0 Object Library", "2.0"),
            ],
            source: Arc::default(),
            ..Self::default()
        }
    }
}

fn library(name: &str, title: &str, version: &str) -> Reference {
    Reference {
        name: name.to_owned(),
        kind: ReferenceKind::Library,
        title: title.to_owned(),
        version: version.to_owned(),
        ..Reference::default()
    }
}
