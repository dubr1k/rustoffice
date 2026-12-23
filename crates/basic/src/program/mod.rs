//! Проект, готовый к исполнению.

mod code;
mod lower;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

pub(crate) use code::{Back, Code, Op, Step, Trap};

use crate::syntax::{self, Expr, Form, Name, Problem, TypeName, Variable};

/// Исходный модуль.
#[derive(Debug, Clone)]
pub struct Source {
    pub name: String,
    pub kind: SourceKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Standard,
    /// Модуль листа, книги или документа: сам является объектом.
    Object,
    Class,
    /// Класс с окном. Первый экземпляр доступен под именем формы.
    Form,
}

/// Модуль, который не удалось разобрать.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    pub module: String,
    pub problem: Problem,
}

#[derive(Debug)]
pub struct Program {
    pub(crate) units: Vec<Unit>,
    names: HashMap<Name, usize>,
}

/// Собранный модуль.
#[derive(Debug)]
pub(crate) struct Unit {
    pub(crate) name: Name,
    pub(crate) title: Rc<str>,
    pub(crate) kind: SourceKind,
    pub(crate) is_explicit: bool,
    pub(crate) base: i32,
    pub(crate) compares_text: bool,
    pub(crate) variables: Vec<(Variable, bool)>,
    pub(crate) constants: HashMap<Name, Constant>,
    pub(crate) records: HashMap<Name, (Vec<Variable>, bool)>,
    pub(crate) enumerations: HashMap<Name, bool>,
    pub(crate) external: Vec<Name>,
    pub(crate) interfaces: Vec<Name>,
    pub(crate) procedures: HashMap<(Name, Access), Rc<Code>>,
    pub(crate) letters: Vec<(char, char, Name)>,
    /// Имена, закрытые от других модулей.
    pub(crate) privates: HashSet<Name>,
    /// Пустая процедура: от её имени считаются постоянные модуля.
    pub(crate) blank: Rc<Code>,
}

/// Постоянная или элемент перечисления.
#[derive(Debug)]
pub(crate) struct Constant {
    pub(crate) value: Option<Expr>,
    /// Прибавка к значению: элементы перечисления идут подряд.
    pub(crate) offset: i32,
    pub(crate) kind: Option<TypeName>,
    pub(crate) is_private: bool,
}

/// Чем вызывается процедура. Свойство — это до трёх процедур с одним именем.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Access {
    Call,
    Let,
    Set,
}

impl Program {
    /// Разбирает все модули. Ни одна строка при этом не исполняется.
    pub fn new(sources: &[Source], constants: &str) -> Result<Self, Mistake> {
        let mut units = Vec::with_capacity(sources.len());
        let mut names = HashMap::new();
        for source in sources {
            let mistake = |problem| Mistake {
                module: source.name.clone(),
                problem,
            };
            let module = syntax::parse(&source.text, constants).map_err(mistake)?;
            let unit = unit(source, module, units.len()).map_err(mistake)?;
            names.insert(unit.name.clone(), units.len());
            units.push(unit);
        }
        Ok(Self { units, names })
    }

    /// Строки одного модуля, на которых можно остановиться, или первая ошибка в
    /// нём. Ни одна строка при этом не исполняется.
    pub fn lines(text: &str, constants: &str) -> Result<BTreeSet<usize>, Problem> {
        let source = Source {
            name: String::new(),
            kind: SourceKind::Standard,
            text: text.to_owned(),
        };
        let done = Self::new(std::slice::from_ref(&source), constants);
        let units = done.map_err(|own| own.problem)?.units;
        let all = units.iter().flat_map(|own| own.procedures.values());
        let lines = all.flat_map(|own| own.steps.iter().map(|step| step.line));
        // Нулевая строка у служебных переходов.
        Ok(lines.filter(|line| *line > 0).collect())
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// Есть ли в модуле процедура, которую можно вызвать без аргументов.
    pub fn has_procedure(&self, module: &str, name: &str) -> bool {
        let unit = self.find(&module.to_lowercase()).map(|at| &self.units[at]);
        unit.is_some_and(|unit| unit.procedure(&name.to_lowercase(), Access::Call).is_some())
    }

    /// Открытое имя из другого стандартного модуля.
    pub(crate) fn public<T>(
        &self,
        module: usize,
        mut find: impl FnMut(&Unit) -> Option<T>,
    ) -> Option<(usize, T)> {
        let own = self.units.iter().enumerate();
        own.filter(|(at, unit)| *at != module && unit.kind == SourceKind::Standard)
            .find_map(|(at, unit)| Some((at, find(unit)?)))
    }
}

impl Unit {
    pub(crate) fn procedure(&self, name: &str, access: Access) -> Option<&Rc<Code>> {
        self.procedures.get(&(name.into(), access))
    }

    /// Процедура, видимая из других модулей.
    pub(crate) fn open_procedure(&self, name: &str, access: Access) -> Option<&Rc<Code>> {
        self.procedure(name, access).filter(|own| !own.is_private)
    }
}

fn unit(source: &Source, module: syntax::Module, at: usize) -> Result<Unit, Problem> {
    let mut constants = HashMap::new();
    for (own, is_private) in module.constants {
        let constant = Constant {
            value: Some(own.value),
            offset: 0,
            kind: own.kind,
            is_private,
        };
        constants.insert(own.name, constant);
    }
    let mut enumerations = HashMap::new();
    for own in module.enumerations {
        let (mut base, mut offset) = (None, 0);
        for (name, value) in own.items {
            if value.is_some() {
                (base, offset) = (value, 0);
            }
            let constant = Constant {
                value: base.clone(),
                offset,
                kind: None,
                is_private: own.is_private,
            };
            constants.insert(name, constant);
            offset += 1;
        }
        enumerations.insert(own.name, own.is_private);
    }
    let mut procedures = HashMap::new();
    for own in module.procedures {
        let access = match own.form {
            Form::Sub | Form::Function | Form::Get => Access::Call,
            Form::Let => Access::Let,
            Form::Set => Access::Set,
        };
        let key = (own.name.clone(), access);
        procedures.insert(key, Rc::new(lower::lower(own, at)?));
    }
    let records = module.records.into_iter();
    let privates = module
        .variables
        .iter()
        .filter(|(_, is_private)| *is_private);
    let privates = privates.map(|(own, _)| own.name.clone()).collect();
    Ok(Unit {
        name: source.name.to_lowercase().into(),
        title: source.name.as_str().into(),
        kind: source.kind,
        is_explicit: module.is_explicit,
        base: module.base,
        compares_text: module.compares_text,
        variables: module.variables,
        constants,
        records: records
            .map(|own| (own.name, (own.fields, own.is_private)))
            .collect(),
        enumerations,
        external: module.external,
        interfaces: module.interfaces,
        procedures,
        letters: module.letters,
        privates,
        blank: Rc::new(Code::blank(at)),
    })
}
