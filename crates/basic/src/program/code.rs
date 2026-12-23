//! Шаги процедуры одним списком. Блоки и циклы превращены в переходы, поэтому
//! `GoTo` в любое место и возврат после ошибки не требуют особых случаев.

use std::rc::Rc;

use crate::syntax::{Expr, Form, Name, Parameter, Statement, Test, TypeName};

#[derive(Debug)]
pub(crate) struct Code {
    pub(crate) name: Name,
    pub(crate) title: Rc<str>,
    /// Номер модуля в программе.
    pub(crate) module: usize,
    pub(crate) form: Form,
    pub(crate) is_private: bool,
    pub(crate) is_static: bool,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) result: Option<TypeName>,
    pub(crate) returns_array: bool,
    pub(crate) steps: Vec<Step>,
    /// Сколько скрытых мест нужно циклам, `With` и `Select`.
    pub(crate) places: usize,
}

impl Code {
    pub(super) fn blank(module: usize) -> Self {
        Self {
            name: "".into(),
            title: "".into(),
            module,
            form: Form::Sub,
            is_private: true,
            is_static: false,
            parameters: Vec::new(),
            result: None,
            returns_array: false,
            steps: Vec::new(),
            places: 0,
        }
    }

    /// Возвращает ли процедура значение.
    pub(crate) fn has_result(&self) -> bool {
        matches!(self.form, Form::Function | Form::Get)
    }
}

#[derive(Debug)]
pub(crate) struct Step {
    /// Строка исходного текста. Ноль — служебный переход.
    pub(crate) line: usize,
    /// Место ближайшего `With`.
    pub(crate) with: Option<usize>,
    pub(crate) op: Op,
}

#[derive(Debug)]
pub(crate) enum Op {
    Run(Statement),
    Jump(usize),
    /// Переход, если условие ложно.
    Unless(Expr, usize),
    /// Переход, если условие верно.
    When(Expr, usize),
    With(usize, Expr),
    /// Запоминает значение `Select Case`.
    Choose(usize, Expr),
    /// Переход, если ни одна проверка не подошла.
    Case(usize, Vec<Test>, usize),
    For {
        place: usize,
        variable: Expr,
        from: Expr,
        to: Expr,
        step: Option<Expr>,
        exit: usize,
    },
    Next {
        place: usize,
        variable: Expr,
        body: usize,
    },
    Each {
        place: usize,
        source: Expr,
    },
    /// Берёт следующий элемент или уходит из цикла.
    Take {
        place: usize,
        variable: Expr,
        exit: usize,
    },
    GoSub(usize),
    Return,
    OnGo(Expr, Vec<usize>, bool),
    OnError(Trap),
    /// `None` — повторить шаг с ошибкой.
    Resume(Option<Back>),
    Leave,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trap {
    Off,
    Next,
    At(usize),
    Forget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Back {
    Next,
    At(usize),
}
