//! Присваивание.

use std::rc::Rc;

use super::names::Found;
use super::place::Spot;
use super::{Break, Machine, Passed};
use crate::fault::Fault;
use crate::program::{Access, SourceKind};
use crate::syntax::{Argument, Expr, Name};
use crate::value::{Object, Value};

/// Куда в итоге попадёт значение.
enum Goal {
    Spot(Spot),
    /// Свойство объекта. Пустое имя — свойство по умолчанию.
    Member(Object, Name, Vec<Passed>),
    Done,
}

impl Machine<'_> {
    /// `is_set` — присваивается сам объект, а не его значение.
    pub(super) fn assign(
        &mut self,
        target: &Expr,
        value: Value,
        is_set: bool,
    ) -> Result<(), Break> {
        if is_set && !matches!(value, Value::Object(_)) {
            return Err(Fault::OBJECT.into());
        }
        match self.goal(target, &value, is_set)? {
            Goal::Done => Ok(()),
            Goal::Member(object, name, passed) => {
                self.set_member(&object, &name, passed, value, is_set)
            }
            Goal::Spot(spot) => {
                // Значение, присвоенное объектной переменной без `Set`, уходит
                // в свойство по умолчанию её объекта.
                if !is_set
                    && let Spot::Slot(slot) = &spot
                    && slot.kind.is_object()
                {
                    let Value::Object(object) = self.read(&spot)? else {
                        return Err(Fault::OBJECT.into());
                    };
                    return self.set_member(&object, &"".into(), Vec::new(), value, false);
                }
                if is_set && let Expr::Name(name) = target {
                    self.listen(name, &value);
                }
                self.write(&spot, value)
            }
        }
    }

    fn goal(&mut self, target: &Expr, value: &Value, is_set: bool) -> Result<Goal, Break> {
        match target {
            Expr::Name(name) => self.goal_name(name, &[], value, is_set),
            Expr::Call(function, arguments) => match &**function {
                Expr::Name(name) => self.goal_name(name, arguments, value, is_set),
                Expr::Member(base, name) => self.goal_member(base, name, arguments, value, is_set),
                other => {
                    let base = self.spot(other)?;
                    self.goal_index(base, arguments)
                }
            },
            Expr::Member(base, name) => self.goal_member(base, name, &[], value, is_set),
            Expr::Bang(base, name) => {
                let Value::Object(object) = self.evaluate(base)? else {
                    return Err(Fault::OBJECT.into());
                };
                let key = Passed::value(Value::from(&**name));
                Ok(Goal::Member(object, "".into(), vec![key]))
            }
            Expr::Bracketed(text) => match self.host.bracket(text)? {
                Value::Object(own) => Ok(Goal::Member(own, "".into(), Vec::new())),
                _ => Err(Fault::COUNT.into()),
            },
            _ => Err(Fault::COUNT.into()),
        }
    }

    fn goal_index(&mut self, base: Spot, arguments: &[Argument]) -> Result<Goal, Break> {
        if arguments.is_empty() {
            return Ok(Goal::Spot(base));
        }
        if let Value::Object(object) = self.read(&base)? {
            let passed = self.passed(arguments)?;
            return Ok(Goal::Member(object, "".into(), passed));
        }
        self.index(base, arguments).map(Goal::Spot)
    }

    fn goal_name(
        &mut self,
        name: &Name,
        arguments: &[Argument],
        value: &Value,
        is_set: bool,
    ) -> Result<Goal, Break> {
        let found = self.find(name)?;
        if let Found::Slot(slot) = found {
            return self.goal_index(Spot::Slot(slot), arguments);
        }
        if let Found::Face(face) = found {
            let passed = self.passed(arguments)?;
            let known = self.host.call(&face, name, &Self::given(passed));
            // Элемент получает значение, остальное — свойства самого окна.
            return Ok(match known {
                Ok(Value::Object(own)) => Goal::Member(own, "".into(), Vec::new()),
                _ => {
                    self.host.set(&face, name, &[], value.clone())?;
                    Goal::Done
                }
            });
        }
        // Property Let этого или другого модуля.
        let module = self.module();
        let access = if is_set { Access::Set } else { Access::Let };
        let program = Rc::clone(&self.program);
        let own = program.units[module].procedure(name, access);
        let me = self.top().me.clone();
        let other = || {
            let own = program.public(module, |unit| unit.open_procedure(name, access).cloned());
            own.map(|(_, code)| (code, None))
        };
        if let Some((code, me)) = own.map(|own| (Rc::clone(own), me)).or_else(other) {
            let mut passed = self.passed(arguments)?;
            passed.push(Passed::value(value.clone()));
            self.invoke(&code, me, passed)?;
            return Ok(Goal::Done);
        }
        if let Found::Unknown = found {
            if let Some(goal) = self.goal_outside(name, arguments, value)? {
                return Ok(goal);
            }
            if arguments.is_empty() {
                return Ok(Goal::Spot(Spot::Slot(self.implicit(name)?)));
            }
        }
        Err(Fault::COUNT.about(&**name).into())
    }

    /// Свойство объекта модуля или объект хозяина: `Range("A1") = 5`.
    fn goal_outside(
        &mut self,
        name: &Name,
        arguments: &[Argument],
        value: &Value,
    ) -> Result<Option<Goal>, Break> {
        let passed = self.passed(arguments)?;
        let given = Self::given(passed);
        if let Some(Object::Foreign(me)) = self.top().me.clone() {
            match self.host.set(&me, name, &given, value.clone()) {
                Err(fault) if fault.number == Fault::MEMBER.number => {}
                result => return Ok(result.map(|()| Some(Goal::Done))?),
            }
        }
        Ok(match self.host.global(name, &given)? {
            Some(Value::Object(own)) => Some(Goal::Member(own, "".into(), Vec::new())),
            Some(_) => return Err(Fault::COUNT.about(&**name).into()),
            None => None,
        })
    }

    fn goal_member(
        &mut self,
        base: &Expr,
        name: &Name,
        arguments: &[Argument],
        value: &Value,
        is_set: bool,
    ) -> Result<Goal, Break> {
        // `Module1.Имя = …`
        if let Expr::Name(own) = base
            && let Found::Unit(at) = self.find(own)?
            && self.program.units[at].kind != SourceKind::Form
        {
            let program = Rc::clone(&self.program);
            let unit = &program.units[at];
            if !unit.privates.contains(name)
                && let Some(slot) = self.shared[at].get(name).cloned()
            {
                return self.goal_index(Spot::Slot(slot), arguments);
            }
            let access = if is_set { Access::Set } else { Access::Let };
            if let Some(code) = unit.open_procedure(name, access) {
                let mut passed = self.passed(arguments)?;
                passed.push(Passed::value(value.clone()));
                let me = self.objects[at].clone();
                self.invoke(code, me, passed)?;
                return Ok(Goal::Done);
            }
        }
        let base = self.spot(base)?;
        match self.read(&base)? {
            Value::Record(_) => {
                let spot = base.deeper(super::place::Index::Field(name.clone()));
                self.goal_index(spot, arguments)
            }
            Value::Object(object) => {
                let passed = self.passed(arguments)?;
                Ok(Goal::Member(object, name.clone(), passed))
            }
            _ => Err(Fault::OBJECT.about(&**name).into()),
        }
    }
}
