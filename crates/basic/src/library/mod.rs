//! Встроенные функции и постоянные языка.

mod constants;
mod conversion;
mod dates;
mod finance;
mod format;
mod information;
mod interaction;
mod math;
mod strings;

use std::collections::HashMap;
use std::sync::LazyLock;

pub(crate) use constants::constant;

use crate::Locale;
use crate::fault::Fault;
use crate::machine::{Break, Machine};
use crate::value::{Rules, Value};

pub(crate) struct Function {
    /// Имя строчными буквами.
    pub(crate) name: &'static str,
    /// Имена параметров. Многоточие в конце — их сколько угодно.
    pub(crate) parameters: &'static [&'static str],
    pub(crate) required: usize,
    /// Объекты передаются как есть, без свойства по умолчанию.
    pub(crate) keeps_objects: bool,
    pub(crate) work: Work,
}

type Plain = fn(Rules, &[Value]) -> Result<Value, Fault>;
type Deep = for<'a, 'b, 'c> fn(&'a mut Machine<'b>, &'c [Value]) -> Result<Value, Break>;

#[derive(Clone, Copy)]
pub(crate) enum Work {
    /// Зависит только от аргументов.
    Plain(Plain),
    /// Нужны часы, окна или вызов кода.
    Machine(Deep),
    /// Файлы, программы и система.
    Blocked,
}

const fn plain(
    name: &'static str,
    parameters: &'static [&'static str],
    required: usize,
    work: Plain,
) -> Function {
    Function {
        name,
        parameters,
        required,
        keeps_objects: false,
        work: Work::Plain(work),
    }
}

/// Функция, которая смотрит на само значение, в том числе на объект.
const fn raw(
    name: &'static str,
    parameters: &'static [&'static str],
    required: usize,
    work: Plain,
) -> Function {
    Function {
        name,
        parameters,
        required,
        keeps_objects: true,
        work: Work::Plain(work),
    }
}

const fn deep(
    name: &'static str,
    parameters: &'static [&'static str],
    required: usize,
    work: Deep,
) -> Function {
    Function {
        name,
        parameters,
        required,
        keeps_objects: true,
        work: Work::Machine(work),
    }
}

const fn blocked(name: &'static str) -> Function {
    Function {
        name,
        parameters: &["..."],
        required: 0,
        keeps_objects: true,
        work: Work::Blocked,
    }
}

/// Всё, что достаёт до файлов, программ, реестра и окружения.
static BLOCKED: &[Function] = &[
    blocked("appactivate"),
    blocked("chdir"),
    blocked("chdrive"),
    blocked("command"),
    blocked("curdir"),
    blocked("deletesetting"),
    blocked("dir"),
    blocked("environ"),
    blocked("eof"),
    blocked("fileattr"),
    blocked("filecopy"),
    blocked("filedatetime"),
    blocked("filelen"),
    blocked("freefile"),
    blocked("getallsettings"),
    blocked("getattr"),
    blocked("getobject"),
    blocked("getsetting"),
    blocked("input"),
    blocked("inputb"),
    blocked("kill"),
    blocked("loadpicture"),
    blocked("loc"),
    blocked("lof"),
    blocked("macscript"),
    blocked("mkdir"),
    blocked("objptr"),
    blocked("rmdir"),
    blocked("savepicture"),
    blocked("savesetting"),
    blocked("sendkeys"),
    blocked("setattr"),
    blocked("shell"),
    blocked("strptr"),
    blocked("varptr"),
];

static FUNCTIONS: LazyLock<HashMap<&'static str, &'static Function>> = LazyLock::new(|| {
    let tables = [
        strings::TABLE,
        conversion::TABLE,
        dates::TABLE,
        math::TABLE,
        information::TABLE,
        interaction::TABLE,
        finance::TABLE,
        BLOCKED,
    ];
    let own = tables.into_iter().flatten();
    own.map(|own| (own.name, own)).collect()
});

pub(crate) fn find(name: &str) -> Option<&'static Function> {
    FUNCTIONS.get(name).copied()
}

/// Имя библиотеки или её раздела перед точкой.
pub(crate) fn is_namespace(name: &str) -> bool {
    matches!(
        name,
        "vba"
            | "strings"
            | "conversion"
            | "datetime"
            | "math"
            | "information"
            | "interaction"
            | "financial"
            | "constants"
    )
}

/// Аргументы функции.
struct Arguments<'v> {
    own: &'v [Value],
    locale: Locale,
}

impl<'v> Arguments<'v> {
    fn new(rules: Rules, own: &'v [Value]) -> Self {
        Self {
            own,
            locale: rules.locale,
        }
    }

    fn get(&self, at: usize) -> Option<&'v Value> {
        let own = self.own.get(at);
        own.filter(|own| !matches!(own, Value::Missing))
    }

    fn value(&self, at: usize) -> Result<&'v Value, Fault> {
        self.get(at).ok_or(Fault::OPTIONAL)
    }

    fn text(&self, at: usize) -> Result<crate::value::Text, Fault> {
        self.value(at)?.to_text(self.locale)
    }

    fn number(&self, at: usize) -> Result<f64, Fault> {
        self.value(at)?.number_in(self.locale)
    }

    fn number_or(&self, at: usize, other: f64) -> Result<f64, Fault> {
        self.get(at)
            .map_or(Ok(other), |own| own.number_in(self.locale))
    }

    fn long(&self, at: usize) -> Result<i32, Fault> {
        self.value(at)?.long(self.locale)
    }

    fn long_or(&self, at: usize, other: i32) -> Result<i32, Fault> {
        self.get(at).map_or(Ok(other), |own| own.long(self.locale))
    }

    /// Неотрицательный размер.
    fn size(&self, at: usize) -> Result<usize, Fault> {
        usize::try_from(self.long(at)?).map_err(|_| Fault::ARGUMENT)
    }

    fn truth_or(&self, at: usize, other: bool) -> Result<bool, Fault> {
        self.get(at).map_or(Ok(other), |own| own.truth(self.locale))
    }

    fn is_null(&self, at: usize) -> bool {
        matches!(self.own.get(at), Some(Value::Null))
    }
}
