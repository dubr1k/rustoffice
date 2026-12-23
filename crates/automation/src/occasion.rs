//! События документа, на которые отвечает его код, и поиск обработчиков.

use std::collections::HashSet;
use std::sync::Arc;

use ro_basic::procedures;
use ro_calc::{Cell, Range, SheetId};
use ro_documents::OpenDocument;
use ro_macros::{ModuleKind, Program, Project};

/// Что случилось с документом.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Occasion {
    /// Документ открыли, и код ему разрешён.
    Open,
    /// Документ создан по шаблону.
    New,
    /// Документ сейчас запишут. `is_elsewhere` — место ещё спросят.
    Save {
        is_elsewhere: bool,
    },
    Print,
    Close,
    /// В книге новый лист.
    Added(SheetId),
    /// Ячейкам дали новое содержимое.
    Changed(SheetId, Vec<Range>),
    /// Формулы листа посчитаны заново.
    Calculated(SheetId),
    /// С листа ушли и на лист пришли.
    Left(SheetId),
    Entered(SheetId),
    Selected(SheetId, Vec<Range>),
    DoubleClicked(SheetId, Cell),
}

/// Имена обработчиков строчными буквами без начала: `Workbook_`, `Worksheet_`.
/// Пустое имя — такого обработчика не бывает.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Names {
    /// В модуле книги или текста.
    pub own: &'static str,
    /// В модуле листа.
    pub sheet: &'static str,
    /// Процедура обычного модуля.
    pub auto: &'static str,
}

impl Names {
    const fn new(own: &'static str, sheet: &'static str, auto: &'static str) -> Self {
        Self { own, sheet, auto }
    }
}

const EXCEL: [Names; 11] = [
    Names::new("open", "", "auto_open"),
    Names::new("beforesave", "", ""),
    Names::new("beforeprint", "", ""),
    Names::new("beforeclose", "", "auto_close"),
    Names::new("newsheet", "", ""),
    Names::new("sheetchange", "change", ""),
    Names::new("sheetcalculate", "calculate", ""),
    Names::new("sheetdeactivate", "deactivate", ""),
    Names::new("sheetactivate", "activate", ""),
    Names::new("sheetselectionchange", "selectionchange", ""),
    Names::new("sheetbeforedoubleclick", "beforedoubleclick", ""),
];

const WORD: [Names; 3] = [
    Names::new("open", "", "autoopen"),
    Names::new("new", "", "autonew"),
    Names::new("close", "", "autoclose"),
];

impl Occasion {
    pub(crate) fn names(&self, program: Program) -> Names {
        match program {
            Program::Excel => match self {
                Self::Open | Self::New => EXCEL[0],
                Self::Save { .. } => EXCEL[1],
                Self::Print => EXCEL[2],
                Self::Close => EXCEL[3],
                Self::Added(_) => EXCEL[4],
                Self::Changed(..) => EXCEL[5],
                Self::Calculated(_) => EXCEL[6],
                Self::Left(_) => EXCEL[7],
                Self::Entered(_) => EXCEL[8],
                Self::Selected(..) => EXCEL[9],
                Self::DoubleClicked(..) => EXCEL[10],
            },
            Program::Word => match self {
                Self::Open => WORD[0],
                Self::New => WORD[1],
                Self::Close => WORD[2],
                _ => Names::default(),
            },
            // У презентаций событий в модулях документа нет.
            Program::PowerPoint => Names::default(),
        }
    }

    pub(crate) fn sheet(&self) -> Option<SheetId> {
        match self {
            Self::Added(sheet)
            | Self::Changed(sheet, _)
            | Self::Calculated(sheet)
            | Self::Left(sheet)
            | Self::Entered(sheet)
            | Self::Selected(sheet, _)
            | Self::DoubleClicked(sheet, _) => Some(*sheet),
            _ => None,
        }
    }

    /// Может ли книга отказаться от действия через `Cancel`.
    pub(crate) fn has_cancel(&self) -> bool {
        matches!(
            self,
            Self::Save { .. } | Self::Print | Self::Close | Self::DoubleClicked(..)
        )
    }
}

fn program(document: &OpenDocument) -> Option<Program> {
    match document {
        OpenDocument::Writer(_) => Some(Program::Word),
        OpenDocument::Sheets(_) => Some(Program::Excel),
        OpenDocument::Slides(_) => Some(Program::PowerPoint),
        OpenDocument::Markdown(_) | OpenDocument::Latex(_) | OpenDocument::Pdf(_) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Own,
    Sheet,
    Auto,
}

#[derive(Debug, Clone)]
struct Handler {
    place: Place,
    /// Имя события, как в [`Names`].
    event: String,
    module: String,
    procedure: String,
}

/// Процедуры проекта, которые запускаются сами.
#[derive(Debug, Clone)]
pub struct Handlers {
    project: Arc<Project>,
    program: Program,
    all: Vec<Handler>,
}

impl Handlers {
    /// `None` — в документе нет макросов.
    pub fn of(document: &OpenDocument) -> Option<Self> {
        let project = Arc::clone(document.macros()?);
        Some(Self::new(project, program(document)?))
    }

    pub(crate) fn new(project: Arc<Project>, program: Program) -> Self {
        let known: &[Names] = match program {
            Program::Excel => &EXCEL,
            Program::Word => &WORD,
            Program::PowerPoint => &[],
        };
        let own = match program {
            Program::Excel => "workbook_",
            _ => "document_",
        };
        let place = |kind: ModuleKind, name: &str| {
            let fits = |event: &str, names: fn(&Names) -> &'static str| {
                !event.is_empty() && known.iter().any(|own| names(own) == event)
            };
            let found = |place, event: &str| Some((place, event.to_owned()));
            match kind {
                ModuleKind::Document => match (name.strip_prefix(own), name.split_once('_')) {
                    (Some(event), _) if fits(event, |own| own.own) => found(Place::Own, event),
                    (_, Some(("worksheet", event))) if fits(event, |own| own.sheet) => {
                        found(Place::Sheet, event)
                    }
                    _ => None,
                },
                ModuleKind::Procedural if fits(name, |own| own.auto) => found(Place::Auto, name),
                _ => None,
            }
        };
        let mut all = Vec::new();
        for module in &project.modules {
            for own in procedures(&module.code) {
                if let Some((place, event)) = place(module.kind, &own.name.to_lowercase()) {
                    all.push(Handler {
                        place,
                        event,
                        module: module.name.clone(),
                        procedure: own.name,
                    });
                }
            }
        }
        Self {
            project,
            program,
            all,
        }
    }

    pub fn is_of(&self, project: &Arc<Project>) -> bool {
        Arc::ptr_eq(&self.project, project)
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Имя обработчика, который ответит на событие.
    pub fn heard(&self, document: &OpenDocument, occasion: &Occasion) -> Option<String> {
        let names = occasion.names(self.program);
        let mut own = self.all.iter();
        let found = own.find(|own| match own.place {
            Place::Own => own.event == names.own,
            Place::Auto => own.event == names.auto,
            Place::Sheet => {
                own.event == names.sheet
                    && occasion.sheet().is_some_and(|sheet| {
                        let OpenDocument::Sheets(book) = document else {
                            return false;
                        };
                        let modules = crate::excel::modules(book.session.model(), &self.project);
                        let name = own.module.to_lowercase();
                        modules.contains(&(name, sheet))
                    })
            }
        });
        found.map(|own| format!("{}.{}", own.module, own.procedure))
    }

    /// Процедуры обычных модулей с этим именем: модуль и процедура.
    pub(crate) fn autos(&self, name: &str) -> Vec<(String, String)> {
        let own = self.all.iter();
        let own = own.filter(|own| own.place == Place::Auto && own.event == name);
        own.map(|own| (own.module.clone(), own.procedure.clone()))
            .collect()
    }
}

/// Окончания имён, похожих на обработчики: `Sheet_Change` даёт `change`. По ним
/// видно, какие события внутри макроса кому-то нужны.
pub(crate) fn endings(project: &Project) -> HashSet<String> {
    let modules = project.modules.iter();
    let modules = modules.filter(|own| own.kind != ModuleKind::Procedural);
    let names = modules.flat_map(|own| procedures(&own.code));
    names
        .filter_map(|own| Some(own.name.rsplit_once('_')?.1.to_lowercase()))
        .collect()
}
