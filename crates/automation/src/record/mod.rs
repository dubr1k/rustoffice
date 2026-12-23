//! Запись действий: шаги истории превращаются в код VBA.
//!
//! Кадры и нажатия не записываются. Код строится по тому, что изменилось в
//! документе, поэтому отменённое в макрос не попадает. Действие, которого нет
//! в объектных моделях, остаётся в коде замечанием, а не пропадает молча.

mod excel;
mod power_point;
mod script;
mod word;

use ro_commands::Edit;
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_macros::{ModuleKind, Program, Project};
use ro_session::{Mark, Tape};

use script::Script;

/// Модуль, в который попадают записанные макросы.
const MODULE: &str = "NewMacros";

/// Идущая запись: место в истории документа, с которого она началась.
#[derive(Debug, Clone)]
pub struct Recorder(Marked);

#[derive(Debug, Clone)]
enum Marked {
    Writer(Mark<ro_writer::Document>),
    Sheets(Mark<ro_sheets::Workbook>),
    Slides(Mark<ro_slides::Presentation>),
}

/// Законченная запись. Код из неё можно строить в другом потоке.
pub struct Recording(Taped);

enum Taped {
    Writer(Box<Tape<ro_writer::Document>>, ro_writer::Selection),
    Sheets(Box<Tape<ro_sheets::Workbook>>, ro_sheets::Selection),
    Slides(Box<Tape<ro_slides::Presentation>>),
}

/// Тело макроса, которое ещё не стоит в проекте.
#[derive(Debug, Clone)]
pub struct Written {
    script: Script,
    program: Program,
}

/// Готовый макрос.
#[derive(Debug, Clone, PartialEq)]
pub struct Recorded {
    pub module: String,
    pub procedure: String,
    /// Правка проекта, которая добавляет макрос.
    pub edit: Edit,
    /// Сколько действий осталось замечаниями.
    pub skipped: usize,
}

impl Recorder {
    /// Начинает запись. `None` — в документах этого вида макросов нет.
    pub fn start(document: &mut OpenDocument) -> Option<Self> {
        Some(Self(match document {
            OpenDocument::Writer(own) => Marked::Writer(own.session.mark()),
            OpenDocument::Sheets(own) => Marked::Sheets(own.session.mark()),
            OpenDocument::Slides(own) => Marked::Slides(own.session.mark()),
            OpenDocument::Markdown(_) | OpenDocument::Latex(_) | OpenDocument::Pdf(_) => {
                return None;
            }
        }))
    }

    /// Собирает сделанное с начала записи. `None` — правок не было.
    pub fn finish(&self, document: &OpenDocument) -> Option<Recording> {
        let (taped, is_empty) = match (&self.0, document) {
            (Marked::Writer(mark), OpenDocument::Writer(own)) => {
                let tape = own.session.tape(mark);
                let is_empty = tape.is_empty();
                (Taped::Writer(Box::new(tape), mark.selection), is_empty)
            }
            (Marked::Sheets(mark), OpenDocument::Sheets(own)) => {
                let tape = own.session.tape(mark);
                let is_empty = tape.is_empty();
                (Taped::Sheets(Box::new(tape), mark.selection), is_empty)
            }
            (Marked::Slides(mark), OpenDocument::Slides(own)) => {
                let tape = own.session.tape(mark);
                let is_empty = tape.is_empty();
                (Taped::Slides(Box::new(tape)), is_empty)
            }
            _ => return None,
        };
        (!is_empty).then_some(Recording(taped))
    }
}

impl Recording {
    /// Строит код. `None` — повторить шаги не удалось.
    pub fn write(self) -> Option<Written> {
        let (script, program) = match self.0 {
            Taped::Writer(tape, start) => (word::record(*tape, start), Program::Word),
            Taped::Sheets(tape, start) => (excel::record(*tape, start), Program::Excel),
            Taped::Slides(tape) => (power_point::record(*tape), Program::PowerPoint),
        };
        let script = script?;
        Some(Written { script, program })
    }
}

impl Written {
    /// Правки были, но объектную модель они не затронули.
    pub fn is_empty(&self) -> bool {
        self.script.is_empty()
    }

    /// Ставит процедуру в конец модуля с записанными макросами. Без проекта
    /// код попадает в новый.
    pub fn placed(&self, project: Option<&Project>, language: Language) -> Recorded {
        let blank;
        let project = match project {
            Some(own) => own,
            None => {
                blank = Project::blank(self.program);
                &blank
            }
        };
        let module = home(project);
        let known = project.module(&module).map(|own| own.code.as_str());
        let procedure = free_procedure(project);
        let code = |is_plain| {
            let body = self.script.body(language, is_plain);
            let known = known.unwrap_or_default();
            let gap = if known.trim().is_empty() { "" } else { "\n" };
            format!("{known}{gap}Sub {procedure}()\n{body}End Sub\n")
        };
        let mut text = code(false);
        let next = match known {
            Some(_) => project.with_code(&module, &text),
            None => project.with_module(&module, ModuleKind::Procedural, &text),
        };
        // Знаков записи может не быть в кодировке проекта.
        if next.is_ok_and(|own| ro_documents::unwritable_code(&own).is_some()) {
            text = code(true);
        }
        Recorded {
            edit: Edit::SetMacro {
                module: module.clone(),
                code: text,
                lines: None,
                kind: None,
            },
            module,
            procedure,
            skipped: self.script.skipped(),
        }
    }
}

/// Обычный модуль для записи. Занятое классом или формой имя не трогается.
fn home(project: &Project) -> String {
    let fits = |name: &str| {
        let own = project.module(name);
        own.is_none_or(|own| own.kind == ModuleKind::Procedural)
            && !project.name.eq_ignore_ascii_case(name)
    };
    let mut names = (1..).map(|own| match own {
        1 => MODULE.to_owned(),
        own => format!("{MODULE}{own}"),
    });
    names.find(|own| fits(own)).unwrap_or_default()
}

/// Свободное имя `Macro1`, `Macro2`… Занятым считается любое упоминание.
fn free_procedure(project: &Project) -> String {
    let mut code: Vec<String> = Vec::new();
    for module in &project.modules {
        code.push(module.name.to_lowercase());
        let words = module.code.split(|own: char| !own.is_alphanumeric());
        let own = words.filter(|own| own.len() > 5).map(str::to_lowercase);
        code.extend(own.filter(|own| own.starts_with("macro")));
    }
    let mut names = (1..).map(|own| format!("Macro{own}"));
    let found = names.find(|own| !code.contains(&own.to_lowercase()));
    found.unwrap_or_default()
}
