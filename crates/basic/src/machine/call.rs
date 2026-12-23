//! Вызовы процедур и встроенных функций.

use std::collections::HashMap;
use std::rc::Rc;

use super::frame::Frame;
use super::names::Found;
use super::place::Spot;
use super::{Break, Machine};
use crate::fault::Fault;
use crate::host::Given;
use crate::library::{Function, Work};
use crate::program::Code;
use crate::syntax::{Argument, Expr, Name, Parameter};
use crate::value::{Array, Kind, Object, Slot, Value, slot};

/// Вычисленный аргумент.
pub(crate) struct Passed {
    pub(super) name: Option<Name>,
    pub(super) value: Value,
    /// Место аргумента, если его можно передать по ссылке.
    pub(super) spot: Option<Spot>,
}

impl Passed {
    pub(crate) fn into_value(self) -> Value {
        self.value
    }

    pub(crate) fn value(value: Value) -> Self {
        Self {
            name: None,
            value,
            spot: None,
        }
    }
}

impl Machine<'_> {
    pub(super) fn passed(&mut self, arguments: &[Argument]) -> Result<Vec<Passed>, Break> {
        let mut output = Vec::with_capacity(arguments.len());
        for own in arguments {
            let Some(expr) = &own.value else {
                output.push(Passed::value(Value::Missing));
                continue;
            };
            let is_place = matches!(expr, Expr::Name(_) | Expr::Call(..) | Expr::Member(..));
            let (value, spot) = if is_place {
                let spot = self.nested(|own| own.spot(expr))?;
                let value = self.read(&spot)?;
                (
                    value,
                    Some(spot).filter(|own| !matches!(own, Spot::Value(_))),
                )
            } else {
                (self.evaluate(expr)?, None)
            };
            output.push(Passed {
                name: own.name.clone(),
                value,
                spot,
            });
        }
        Ok(output)
    }

    pub(super) fn given(passed: Vec<Passed>) -> Vec<Given> {
        let own = passed.into_iter().map(|own| Given {
            name: own.name,
            value: own.value,
        });
        own.collect()
    }

    /// Выполняет процедуру до конца.
    pub(super) fn invoke(
        &mut self,
        code: &Rc<Code>,
        me: Option<Object>,
        passed: Vec<Passed>,
    ) -> Result<Value, Break> {
        if self.frames.len() >= self.limits.calls {
            return Err(Fault::STACK.into());
        }
        let mut locals = HashMap::new();
        let mut back = Vec::new();
        self.bind(code, passed, &mut locals, &mut back)?;
        let result = match code.has_result() {
            true => Some(self.within(code.module, |own| {
                let mut kind = own.kind(code.result.as_ref(), Some(&code.name))?;
                if code.returns_array {
                    kind = Kind::Array(Box::new(kind));
                }
                own.fresh(kind)
            })?),
            false => None,
        };
        if let Some(own) = &result {
            locals.insert(code.name.clone(), Rc::clone(own));
        }
        self.frames.push(Frame::new(Rc::clone(code), me, locals));
        let output = self.nested(Self::run);
        let frame = self.frames.pop();
        // Объекты процедуры освобождаются до того, как продолжит вызвавший.
        drop(frame);
        output?;
        for (from, to) in back {
            let value = from.value.borrow().clone();
            self.write(&to, value)?;
        }
        let Some(result) = result else {
            return Ok(Value::Empty);
        };
        self.read(&Spot::Slot(result))
    }

    /// Раскладывает аргументы по параметрам.
    fn bind(
        &mut self,
        code: &Rc<Code>,
        passed: Vec<Passed>,
        locals: &mut HashMap<Name, Slot>,
        back: &mut Vec<(Slot, Spot)>,
    ) -> Result<(), Break> {
        let parameters = &code.parameters;
        let mut places: Vec<Option<Passed>> = Vec::new();
        places.resize_with(parameters.len(), || None);
        let mut rest = Vec::new();
        let has_list = parameters.last().is_some_and(|own| own.is_list);
        let plain = parameters.len() - usize::from(has_list);
        for (at, own) in passed.into_iter().enumerate() {
            let at = match &own.name {
                Some(name) => {
                    let found = parameters.iter().position(|own| own.name == *name);
                    found.ok_or_else(|| Fault::NAMED.about(&**name))?
                }
                None => at,
            };
            if at < plain {
                places[at] = Some(own);
            } else if has_list {
                rest.push(own.value);
            } else {
                return Err(Fault::COUNT.about(&*code.title).into());
            }
        }
        for (own, passed) in parameters.iter().zip(places) {
            if own.is_list {
                let list = Array::list(Kind::Variant, 0, std::mem::take(&mut rest));
                let kind = Kind::Array(Box::new(Kind::Variant));
                locals.insert(own.name.clone(), slot(kind, Value::Array(Rc::new(list))));
                continue;
            }
            let passed = passed.filter(|own| !matches!(own.value, Value::Missing));
            let slot = self.parameter(code, own, passed, back)?;
            locals.insert(own.name.clone(), slot);
        }
        Ok(())
    }

    fn parameter(
        &mut self,
        code: &Rc<Code>,
        own: &Parameter,
        passed: Option<Passed>,
        back: &mut Vec<(Slot, Spot)>,
    ) -> Result<Slot, Break> {
        let kind = self.within(code.module, |machine| {
            machine.kind(own.kind.as_ref(), Some(&own.name))
        })?;
        let kind = match own.is_array {
            true => Kind::Array(Box::new(kind)),
            false => kind,
        };
        let Some(passed) = passed else {
            if !own.is_optional {
                return Err(Fault::OPTIONAL.about(&*own.name).into());
            }
            let value = self.within(code.module, |machine| match &own.default {
                Some(expr) => {
                    let value = machine.scalar(expr)?;
                    Ok(value.coerce(&kind, machine.locale)?)
                }
                None if kind == Kind::Variant => Ok(Value::Missing),
                None => machine.blank(&kind),
            })?;
            return Ok(slot(kind, value));
        };
        // Переменная того же типа делится, остальное копируется и при
        // передаче по ссылке возвращается на место.
        if !own.is_by_value
            && let Some(Spot::Slot(own)) = &passed.spot
            && (own.kind == kind || (own.kind.is_object() && kind.is_object()))
        {
            return Ok(Rc::clone(own));
        }
        let value = match (&passed.value, &kind) {
            (Value::Object(_), Kind::Variant) => passed.value,
            (Value::Object(_), kind) if !kind.is_object() => self.plain(passed.value)?,
            _ => passed.value,
        };
        let is_array = matches!(value, Value::Array(_));
        let value = match kind {
            // Массив другого типа сообщит об ошибке сам.
            Kind::Array(_) if !is_array => return Err(Fault::TYPE.about(&*own.name).into()),
            _ => value.coerce(&kind, self.locale)?,
        };
        let slot = slot(kind, value);
        if let Some(spot) = passed.spot.filter(|_| !own.is_by_value) {
            back.push((Rc::clone(&slot), spot));
        }
        Ok(slot)
    }

    /// Встроенная функция.
    pub(super) fn library(
        &mut self,
        function: &'static Function,
        passed: Vec<Passed>,
    ) -> Result<Value, Break> {
        self.tick()?;
        if let Work::Blocked = function.work {
            return Err(Break::Blocked(function.name.to_owned()));
        }
        let mut values: Vec<Value> = Vec::with_capacity(passed.len());
        for (at, own) in passed.into_iter().enumerate() {
            let at = match &own.name {
                Some(name) => {
                    let mut known = function.parameters.iter();
                    let found = known.position(|own| own.eq_ignore_ascii_case(name));
                    found.ok_or_else(|| Fault::NAMED.about(&**name))?
                }
                None => at,
            };
            let value = match function.keeps_objects {
                true => own.value,
                false => self.plain(own.value)?,
            };
            if values.len() <= at {
                values.resize_with(at + 1, || Value::Missing);
            }
            values[at] = value;
        }
        let is_open = function.parameters.last() == Some(&"...");
        if !is_open && values.len() > function.parameters.len() {
            return Err(Fault::COUNT.about(function.name).into());
        }
        let known = values.iter().take(function.required);
        let known = known.filter(|own| !matches!(own, Value::Missing)).count();
        if known < function.required && !function.keeps_objects {
            return Err(Fault::OPTIONAL.about(function.name).into());
        }
        match function.work {
            Work::Plain(run) => Ok(run(self.rules(), &values)?),
            Work::Machine(run) => run(self, &values),
            Work::Blocked => Err(Break::Blocked(function.name.to_owned())),
        }
    }

    /// Вызов по имени, набранному в коде: `Application.Run "Module1.Main"`.
    pub(super) fn run_named(&mut self, name: &str, passed: Vec<Passed>) -> Result<Value, Break> {
        // Имя книги перед восклицательным знаком: 'Книга.xlsm'!Main.
        let name = name.rsplit('!').next().unwrap_or(name).to_lowercase();
        let unknown = || Break::Fault(Fault::UNKNOWN.about(&*name));
        if let Some((module, name)) = name.split_once('.') {
            let program = Rc::clone(&self.program);
            let at = program.find(module).ok_or_else(unknown)?;
            let code = program.units[at].open_procedure(name, crate::program::Access::Call);
            let code = code.ok_or_else(unknown)?;
            let me = self.object(at)?;
            return self.invoke(code, me, passed);
        }
        match self.find(&name.as_str().into())? {
            Found::Code(code, me) => self.invoke(&code, me, passed),
            _ => Err(unknown()),
        }
    }
}
