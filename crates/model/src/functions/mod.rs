//! Функции DAX. Аргументы приходят невычисленными: одни функции меняют для них
//! контекст, другие читают сами ссылки на столбцы.

mod aggregate;
mod dates;
mod filters;
mod regression;
mod report;
mod rollup;
mod scalars;
mod tables;
mod text;
mod time;
mod window;
mod worksheet;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use crate::dataset::Place;
use crate::eval::{Eval, Node, Out, Rel};
use crate::fault::Fault;
use crate::scalar::Scalar;

pub(crate) type Call = fn(&mut Eval<'_>, &[Option<Node>]) -> Out;

pub(crate) struct Function {
    pub name: &'static str,
    pub least: usize,
    pub most: usize,
    pub is_table: bool,
    pub call: Call,
}

impl std::fmt::Debug for Function {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl Function {
    /// Функция с одним аргументом-столбцом: итог или список значений.
    pub fn totals_column(&self) -> bool {
        matches!(
            self.name,
            "VALUES" | "DISTINCT" | "ALL" | "HASONEVALUE" | "SELECTEDVALUE" | "ISFILTERED"
        ) || aggregate::TABLE.iter().any(|own| own.name == self.name)
    }

    /// Столбец в аргументе относится к итогу, а не к текущей строке.
    pub fn reads_columns(&self, count: usize) -> bool {
        self.is_table
            || match self.name {
                "MIN" | "MAX" => count == 1,
                "CALCULATE" | "COUNTROWS" | "SELECTEDVALUE" | "HASONEVALUE" | "ISFILTERED"
                | "ISCROSSFILTERED" | "HASONEFILTER" | "ISINSCOPE" | "ISEMPTY" | "RANKX"
                | "RANK" | "ROWNUMBER" | "CONCATENATEX" | "LOOKUPVALUE" => true,
                name => aggregate::TABLE.iter().any(|own| own.name == name),
            }
    }
}

const ANY: usize = usize::MAX;

/// Функция, которая возвращает значение.
const fn plain(name: &'static str, least: usize, most: usize, call: Call) -> Function {
    Function {
        name,
        least,
        most,
        is_table: false,
        call,
    }
}

/// Функция, которая возвращает таблицу.
const fn table(name: &'static str, least: usize, most: usize, call: Call) -> Function {
    Function {
        name,
        least,
        most,
        is_table: true,
        call,
    }
}

static INDEX: LazyLock<HashMap<&'static str, &'static Function>> = LazyLock::new(|| {
    [
        aggregate::TABLE,
        dates::TABLE,
        filters::TABLE,
        regression::TABLE,
        report::TABLE,
        rollup::TABLE,
        scalars::TABLE,
        tables::TABLE,
        text::TABLE,
        time::TABLE,
        window::TABLE,
        worksheet::TABLE,
    ]
    .into_iter()
    .flatten()
    .map(|own| (own.name, own))
    .collect()
});

pub(crate) fn find(name: &str) -> Option<&'static Function> {
    INDEX.get(name).copied()
}

/// Имена функций для подсказок и проверки охвата.
pub fn names() -> Vec<&'static str> {
    let mut names: Vec<_> = INDEX.keys().copied().collect();
    names.sort_unstable();
    names
}

/// Доступ к аргументам по номеру.
trait Arguments {
    fn node(&self, at: usize) -> Option<&Node>;

    fn need(&self, at: usize) -> Result<&Node, Fault> {
        self.node(at).ok_or_else(|| {
            Fault::new(
                format!("не задан аргумент {}", at + 1),
                format!("argument {} is missing", at + 1),
            )
        })
    }

    fn value(&self, at: usize, eval: &mut Eval<'_>) -> Result<Scalar, Fault> {
        match self.node(at) {
            Some(node) => eval.value(node),
            None => Ok(Scalar::Blank),
        }
    }

    fn number(&self, at: usize, eval: &mut Eval<'_>) -> Result<Option<f64>, Fault> {
        self.value(at, eval)?.number()
    }

    fn number_or(&self, at: usize, eval: &mut Eval<'_>, other: f64) -> Result<f64, Fault> {
        Ok(self.number(at, eval)?.unwrap_or(other))
    }

    fn table(&self, at: usize, eval: &mut Eval<'_>) -> Result<Rc<Rel>, Fault> {
        eval.table(self.need(at)?)
    }

    fn place(&self, at: usize) -> Result<Place, Fault> {
        self.need(at)?.place().ok_or_else(|| {
            Fault::new(
                "нужна ссылка на столбец модели",
                "a reference to a model column is required",
            )
        })
    }

    /// Ключевое слово или текст вместо него.
    fn word(&self, at: usize) -> Option<&str> {
        self.node(at).and_then(Node::word)
    }

    fn name(&self, at: usize, eval: &mut Eval<'_>) -> Result<String, Fault> {
        Ok(self.value(at, eval)?.string().to_string())
    }
}

impl Arguments for [Option<Node>] {
    fn node(&self, at: usize) -> Option<&Node> {
        self.get(at).and_then(Option::as_ref)
    }
}

fn number(value: f64) -> Out {
    Ok(Scalar::Number(value).into())
}

fn logical(value: bool) -> Out {
    Ok(Scalar::Logical(value).into())
}

fn blank() -> Out {
    Ok(Scalar::Blank.into())
}
