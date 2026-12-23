//! Правка проекта. Каждая правка даёт новый проект: прежний остаётся в истории
//! отмен.

use ro_i18n::{Language, Localize, localized_error, tr};

use crate::{Module, ModuleKind, Project};

/// Длиннее имён редактор Office не принимает.
const MAX_NAME: usize = 31;
/// Больше кода в одном модуле не бывает: редактор Office останавливается раньше.
const MAX_CODE: usize = 4 << 20;
const MAX_MODULES: usize = 2_000;

/// Вид модуля и служебные строки класса: Office ждёт их именно такими.
const CLASS: &str = "Attribute VB_Base = \"0{FCFB3D2A-A0FA-1068-A738-08002B3371B5}\"\n\
Attribute VB_GlobalNameSpace = False\n\
Attribute VB_Creatable = False\n\
Attribute VB_PredeclaredId = False\n\
Attribute VB_Exposed = False\n\
Attribute VB_TemplateDerived = False\n\
Attribute VB_Customizable = False\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroError {
    /// Автор закрыл проект паролем.
    Locked,
    Damaged,
    Missing(String),
    /// Имя уже занято другим модулем или самим проектом.
    Taken(String),
    /// Имя не годится для модуля.
    Name(String),
    /// Модуль документа или формы нельзя создать, переименовать или удалить.
    Bound(String),
    /// Кода или модулей слишком много.
    Large,
    Lines(usize),
}

impl Localize for MacroError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Locked => language
                .pick(
                    "проект VBA закрыт паролем автора, менять его нельзя",
                    "the VBA project is locked by its author and cannot be changed",
                )
                .to_owned(),
            Self::Damaged => language
                .pick(
                    "проект VBA прочитан не полностью, правка потеряла бы его часть",
                    "the VBA project was not read in full, an edit would lose a part of it",
                )
                .to_owned(),
            Self::Missing(name) => tr!(
                language,
                "модуля «{name}» нет",
                "there is no module “{name}”"
            ),
            Self::Taken(name) => tr!(
                language,
                "имя «{name}» уже занято",
                "the name “{name}” is already used"
            ),
            Self::Name(name) => tr!(
                language,
                "«{name}» не подходит для имени модуля: нужны буквы, цифры и подчёркивание, первой — буква, не больше {MAX_NAME} знаков",
                "“{name}” cannot be a module name: use letters, digits and underscores, start with a letter, {MAX_NAME} characters at most"
            ),
            Self::Bound(name) => tr!(
                language,
                "модуль «{name}» связан с документом или формой, создать, переименовать или удалить его отдельно нельзя",
                "module “{name}” belongs to the document or a form and cannot be created, renamed or deleted on its own"
            ),
            Self::Large => language
                .pick(
                    "в проекте слишком много кода",
                    "the project has too much code",
                )
                .to_owned(),
            Self::Lines(count) => tr!(
                language,
                "строк в модуле {count}, заменить можно только их",
                "the module has {count} lines, only those can be replaced"
            ),
        }
    }
}

localized_error!(MacroError);

impl Project {
    /// Можно ли менять проект.
    pub fn check_editable(&self) -> Result<(), MacroError> {
        if self.protection.is_closed() {
            return Err(MacroError::Locked);
        }
        match self.is_damaged || self.modules.iter().any(|own| own.is_damaged) {
            true => Err(MacroError::Damaged),
            false => Ok(()),
        }
    }

    fn place(&self, name: &str) -> Result<usize, MacroError> {
        let wanted = name.to_lowercase();
        let mut modules = self.modules.iter();
        let place = modules.position(|own| own.name.to_lowercase() == wanted);
        place.ok_or_else(|| MacroError::Missing(name.to_owned()))
    }

    fn check_name(&self, name: &str, own: Option<usize>) -> Result<(), MacroError> {
        let mut letters = name.chars();
        let is_plain = letters.next().is_some_and(char::is_alphabetic)
            && letters.all(|own| own.is_alphanumeric() || own == '_')
            && name.chars().count() <= MAX_NAME;
        if !is_plain {
            return Err(MacroError::Name(name.to_owned()));
        }
        let wanted = name.to_lowercase();
        let mut others = self.modules.iter().enumerate();
        let is_taken = self.name.to_lowercase() == wanted
            || others.any(|(at, known)| Some(at) != own && known.name.to_lowercase() == wanted);
        match is_taken {
            true => Err(MacroError::Taken(name.to_owned())),
            false => Ok(()),
        }
    }

    /// Проект с новым кодом модуля.
    pub fn with_code(&self, name: &str, code: &str) -> Result<Self, MacroError> {
        self.check_editable()?;
        let place = self.place(name)?;
        let mut output = self.clone();
        output.modules[place].code = plain(code)?;
        Ok(output)
    }

    /// Заменяет строки с `first` по `last`, считая с единицы. Пустой текст
    /// удаляет их.
    pub fn with_lines(
        &self,
        name: &str,
        (first, last): (usize, usize),
        code: &str,
    ) -> Result<Self, MacroError> {
        let place = self.place(name)?;
        let known: Vec<&str> = self.modules[place].code.lines().collect();
        if first == 0 || last < first || last > known.len() {
            return Err(MacroError::Lines(known.len()));
        }
        let code = plain(code)?;
        let lines = known[..first - 1].iter().copied();
        let lines = lines
            .chain(code.lines())
            .chain(known[last..].iter().copied());
        self.with_code(name, &lines.collect::<Vec<_>>().join("\n"))
    }

    /// Проект с ещё одним модулем.
    pub fn with_module(
        &self,
        name: &str,
        kind: ModuleKind,
        code: &str,
    ) -> Result<Self, MacroError> {
        self.check_editable()?;
        self.check_name(name, None)?;
        if self.modules.len() >= MAX_MODULES {
            return Err(MacroError::Large);
        }
        let service = match kind {
            ModuleKind::Procedural => "",
            ModuleKind::Class => CLASS,
            ModuleKind::Document | ModuleKind::Form => {
                return Err(MacroError::Bound(name.to_owned()));
            }
        };
        let mut output = self.clone();
        output.modules.push(Module {
            name: name.to_owned(),
            kind,
            header: format!("Attribute VB_Name = \"{name}\"\n{service}"),
            code: plain(code)?,
            ..Module::default()
        });
        Ok(output)
    }

    pub fn renamed(&self, name: &str, to: &str) -> Result<Self, MacroError> {
        self.check_editable()?;
        let place = self.free(name)?;
        self.check_name(to, Some(place))?;
        let mut output = self.clone();
        let module = &mut output.modules[place];
        let lines = module.header.lines().map(|line| {
            let mut words = line.split_whitespace().skip(1);
            match words.next().is_some_and(|own| own == "VB_Name") {
                true => format!("Attribute VB_Name = \"{to}\"\n"),
                false => format!("{line}\n"),
            }
        });
        module.header = lines.collect();
        module.name = to.to_owned();
        Ok(output)
    }

    pub fn without(&self, name: &str) -> Result<Self, MacroError> {
        self.check_editable()?;
        let place = self.free(name)?;
        let mut output = self.clone();
        output.modules.remove(place);
        Ok(output)
    }

    /// Модуль, который ни с чем в документе не связан.
    fn free(&self, name: &str) -> Result<usize, MacroError> {
        let place = self.place(name)?;
        match self.modules[place].kind {
            ModuleKind::Procedural | ModuleKind::Class => Ok(place),
            ModuleKind::Document | ModuleKind::Form => Err(MacroError::Bound(name.to_owned())),
        }
    }

    /// Свободное имя нового модуля: `Module1`, `Class2`.
    pub fn free_name(&self, kind: ModuleKind) -> String {
        let start = match kind {
            ModuleKind::Class => "Class",
            _ => "Module",
        };
        let names = (1..).map(|number| format!("{start}{number}"));
        let mut free = names.filter(|name| self.check_name(name, None).is_ok());
        free.next().unwrap_or_default()
    }

    /// Совпадает ли то, что видит и меняет пользователь. Исходный файл и место
    /// модуля в нём не сравниваются: после записи они другие.
    pub fn says_same(&self, other: &Self) -> bool {
        let part = |own: &Module| {
            (
                own.name.clone(),
                own.kind,
                own.header.trim_end().to_owned(),
                own.code.trim_end().to_owned(),
            )
        };
        self.is_damaged == other.is_damaged
            && self.name == other.name
            && self.modules.len() == other.modules.len()
            && self
                .modules
                .iter()
                .zip(&other.modules)
                .all(|(one, other)| part(one) == part(other))
    }
}

/// Код без знаков возврата каретки и без служебных строк: они попадают в текст
/// вместе с модулем, выгруженным из Office.
fn plain(code: &str) -> Result<String, MacroError> {
    if code.len() > MAX_CODE {
        return Err(MacroError::Large);
    }
    let code = code.replace("\r\n", "\n").replace(['\r', '\0'], "\n");
    let is_service = |line: &&str| line.trim_start().starts_with("Attribute VB_");
    let size: usize = code
        .split_inclusive('\n')
        .take_while(is_service)
        .map(str::len)
        .sum();
    let mut code = code[size..].to_owned();
    if !code.is_empty() && !code.ends_with('\n') {
        code.push('\n');
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let empty = Project {
            name: "Project".into(),
            ..Project::default()
        };
        let code = "Sub A()\r\n    x = 1\r\nEnd Sub";
        empty
            .with_module("Main", ModuleKind::Procedural, code)
            .unwrap()
    }

    #[test]
    fn edits_give_a_new_project() {
        let before = project();
        assert_eq!(before.modules[0].code, "Sub A()\n    x = 1\nEnd Sub\n");
        let after = before.with_lines("main", (2, 2), "    x = 2\n    y = 3");
        let after = after.unwrap();
        assert_eq!(after.modules[0].code.lines().count(), 4);
        assert_eq!(before.modules[0].lines(), 3);
        let after = after.renamed("Main", "Start").unwrap();
        assert_eq!(after.modules[0].header, "Attribute VB_Name = \"Start\"\n");
        assert!(!after.says_same(&before));
        assert!(after.without("Start").unwrap().modules.is_empty());
    }

    #[test]
    fn refuses_bad_names_places_and_locked_projects() {
        let own = project();
        let add = |name: &str| own.with_module(name, ModuleKind::Class, "").unwrap_err();
        assert_eq!(add("MAIN"), MacroError::Taken("MAIN".into()));
        assert_eq!(add("project"), MacroError::Taken("project".into()));
        assert_eq!(add("1st"), MacroError::Name("1st".into()));
        assert_eq!(
            own.with_lines("Main", (3, 9), "").unwrap_err(),
            MacroError::Lines(3)
        );
        let mut locked = own.clone();
        locked.protection.is_locked = true;
        assert_eq!(locked.without("Main").unwrap_err(), MacroError::Locked);
        assert_eq!(own.free_name(ModuleKind::Procedural), "Module1");
    }

    #[test]
    fn exported_module_loses_service_lines() {
        let code = "Attribute VB_Name = \"X\"\nSub A()\nEnd Sub\n";
        let own = project().with_code("Main", code).unwrap();
        assert_eq!(own.modules[0].code, "Sub A()\nEnd Sub\n");
    }
}
