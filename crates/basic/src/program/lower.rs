//! Перевод операторов в список шагов.

use std::collections::HashMap;

use ro_i18n::Phrase;

use super::code::{Back, Code, Op, Step, Trap};
use crate::syntax::{
    Block, Exit, Line, Loop, Name, OnError, Problem, Procedure, Resume, Statement,
};

const LABEL: Phrase = Phrase::new("такой метки нет", "there is no such label");
const EXIT: Phrase = Phrase::new("выход стоит вне цикла", "the exit is outside a loop");

pub(super) fn lower(procedure: Procedure, module: usize) -> Result<Code, Problem> {
    let mut lower = Lower::default();
    lower.block(procedure.body)?;
    // Последняя строка нужна отладке: на ней видно готовый результат.
    lower.line = procedure.last;
    lower.push(Op::Leave);
    lower.finish()?;
    Ok(Code {
        name: procedure.name,
        title: procedure.title,
        module,
        form: procedure.form,
        is_private: procedure.is_private,
        is_static: procedure.is_static,
        parameters: procedure.parameters,
        result: procedure.result,
        returns_array: procedure.returns_array,
        steps: lower.steps,
        places: lower.places,
    })
}

#[derive(Default)]
struct Lower {
    steps: Vec<Step>,
    line: usize,
    places: usize,
    with: Option<usize>,
    labels: HashMap<Name, usize>,
    /// Переходы к меткам. Метка может стоять ниже, поэтому адрес ставится в
    /// конце: шаг, номер адреса в нём, имя метки и строка.
    jumps: Vec<(usize, usize, Name, usize)>,
    loops: Vec<Open>,
}

/// Незакрытый цикл и шаги, которые из него выходят.
struct Open {
    kind: Exit,
    exits: Vec<usize>,
}

impl Lower {
    fn push(&mut self, op: Op) -> usize {
        self.steps.push(Step {
            line: self.line,
            with: self.with,
            op,
        });
        self.steps.len() - 1
    }

    /// Служебный переход, в отладке не видный.
    fn jump(&mut self, to: usize) -> usize {
        let at = self.push(Op::Jump(to));
        self.steps[at].line = 0;
        at
    }

    fn place(&mut self) -> usize {
        self.places += 1;
        self.places - 1
    }

    fn label(&mut self, op: Op, labels: Vec<Name>) {
        let at = self.push(op);
        let labels = labels.into_iter().enumerate();
        let line = self.line;
        self.jumps
            .extend(labels.map(|(index, name)| (at, index, name, line)));
    }

    /// Направляет шаг на следующий, который будет добавлен.
    fn land(&mut self, at: usize) {
        let to = self.steps.len();
        self.direct(at, 0, to);
    }

    fn direct(&mut self, at: usize, index: usize, to: usize) {
        match &mut self.steps[at].op {
            Op::Jump(own)
            | Op::Unless(_, own)
            | Op::When(_, own)
            | Op::Case(_, _, own)
            | Op::GoSub(own)
            | Op::OnError(Trap::At(own))
            | Op::Resume(Some(Back::At(own)))
            | Op::For { exit: own, .. }
            | Op::Take { exit: own, .. } => *own = to,
            Op::OnGo(_, own, _) => own[index] = to,
            _ => {}
        }
    }

    fn finish(&mut self) -> Result<(), Problem> {
        for (at, index, name, line) in std::mem::take(&mut self.jumps) {
            let Some(to) = self.labels.get(&name).copied() else {
                return Err(Problem::new(line, LABEL, &*name));
            };
            self.direct(at, index, to);
        }
        Ok(())
    }

    fn block(&mut self, block: Block) -> Result<(), Problem> {
        block.into_iter().try_for_each(|line| self.statement(line))
    }

    fn statement(&mut self, Line { number, statement }: Line) -> Result<(), Problem> {
        self.line = number;
        match statement {
            Statement::Label(name) => {
                let at = self.steps.len();
                if self.labels.insert(name.clone(), at).is_some() {
                    let text = Phrase::new("метка повторяется", "the label is repeated");
                    return Err(Problem::new(number, text, &*name));
                }
            }
            Statement::If(branches, other) => {
                let mut ends = Vec::new();
                for (condition, body) in branches {
                    let at = self.push(Op::Unless(condition, 0));
                    self.block(body)?;
                    ends.push(self.jump(0));
                    self.land(at);
                }
                self.block(other.unwrap_or_default())?;
                ends.into_iter().for_each(|at| self.land(at));
            }
            Statement::Select(value, cases, other) => {
                let place = self.place();
                self.push(Op::Choose(place, value));
                let mut ends = Vec::new();
                for case in cases {
                    self.line = case.number;
                    let at = self.push(Op::Case(place, case.tests, 0));
                    self.block(case.body)?;
                    ends.push(self.jump(0));
                    self.land(at);
                }
                self.block(other.unwrap_or_default())?;
                ends.into_iter().for_each(|at| self.land(at));
            }
            Statement::For {
                variable,
                from,
                to,
                step,
                body,
                end,
            } => {
                let place = self.place();
                let start = self.push(Op::For {
                    place,
                    variable: variable.clone(),
                    from,
                    to,
                    step,
                    exit: 0,
                });
                self.cycle(Exit::For, |own| {
                    own.block(body)?;
                    own.line = end;
                    own.push(Op::Next {
                        place,
                        variable,
                        body: start + 1,
                    });
                    Ok(())
                })?;
                self.land(start);
            }
            Statement::Each(variable, source, body, end) => {
                let place = self.place();
                self.push(Op::Each { place, source });
                let start = self.push(Op::Take {
                    place,
                    variable,
                    exit: 0,
                });
                self.cycle(Exit::For, |own| {
                    own.block(body)?;
                    own.line = end;
                    own.jump(start);
                    Ok(())
                })?;
                self.land(start);
            }
            Statement::Do(own) => self.repeat(own)?,
            Statement::With(object, body) => {
                let place = self.place();
                self.push(Op::With(place, object));
                let outer = self.with.replace(place);
                self.block(body)?;
                self.with = outer;
            }
            Statement::GoTo(name) => self.label(Op::Jump(0), vec![name]),
            Statement::GoSub(name) => self.label(Op::GoSub(0), vec![name]),
            Statement::Return => {
                self.push(Op::Return);
            }
            Statement::OnGo(value, names, returns) => {
                self.label(Op::OnGo(value, vec![0; names.len()], returns), names);
            }
            Statement::OnError(own) => match own {
                OnError::GoTo(name) => self.label(Op::OnError(Trap::At(0)), vec![name]),
                OnError::Next => {
                    self.push(Op::OnError(Trap::Next));
                }
                OnError::Off => {
                    self.push(Op::OnError(Trap::Off));
                }
                OnError::Forget => {
                    self.push(Op::OnError(Trap::Forget));
                }
            },
            Statement::Resume(own) => match own {
                Resume::At(name) => self.label(Op::Resume(Some(Back::At(0))), vec![name]),
                Resume::Next => {
                    self.push(Op::Resume(Some(Back::Next)));
                }
                Resume::Same => {
                    self.push(Op::Resume(None));
                }
            },
            Statement::Exit(Exit::Procedure) => {
                self.push(Op::Leave);
            }
            Statement::Exit(kind) => {
                let at = self.push(Op::Jump(0));
                let open = self.loops.iter_mut().rev().find(|own| own.kind == kind);
                let Some(open) = open else {
                    return Err(Problem::new(number, EXIT, ""));
                };
                open.exits.push(at);
            }
            Statement::End => {
                self.push(Op::End);
            }
            other => {
                self.push(Op::Run(other));
            }
        }
        Ok(())
    }

    /// Тело цикла. Выходы из него ведут на шаг сразу за ним.
    fn cycle(
        &mut self,
        kind: Exit,
        body: impl FnOnce(&mut Self) -> Result<(), Problem>,
    ) -> Result<(), Problem> {
        self.loops.push(Open {
            kind,
            exits: Vec::new(),
        });
        body(self)?;
        let open = self.loops.pop();
        let exits = open.into_iter().flat_map(|own| own.exits);
        exits.for_each(|at| self.land(at));
        Ok(())
    }

    fn repeat(&mut self, own: Loop) -> Result<(), Problem> {
        let start = self.steps.len();
        let mut leaves = None;
        let (is_until, is_after) = (own.is_until, own.is_after);
        let mut condition = own.condition;
        if !is_after && let Some(condition) = condition.take() {
            leaves = Some(self.push(match is_until {
                true => Op::When(condition, 0),
                false => Op::Unless(condition, 0),
            }));
        }
        let (body, end) = (own.body, own.end);
        let work = |lower: &mut Self| {
            lower.block(body)?;
            lower.line = end;
            match condition {
                Some(condition) if is_until => lower.push(Op::Unless(condition, start)),
                Some(condition) => lower.push(Op::When(condition, start)),
                None => lower.jump(start),
            };
            Ok(())
        };
        // `While … Wend` для `Exit Do` прозрачен.
        match own.is_while {
            true => work(self)?,
            false => self.cycle(Exit::Do, work)?,
        }
        if let Some(at) = leaves {
            self.land(at);
        }
        Ok(())
    }
}
