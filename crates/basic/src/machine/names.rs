//! Имена, типы и постоянные.

use std::collections::HashMap;
use std::rc::Rc;

use super::{Break, Machine};
use crate::fault::Fault;
use crate::library::{self, Function};
use crate::program::{Access, Code, Constant, SourceKind};
use crate::syntax::{Name, TypeName, Variable};
use crate::value::{
    Array, Collection, Dictionary, Foreign, Kind, Object, Record, Slot, Value, slot,
};

/// Записи внутри записей глубже не бывают.
const MAX_NESTING: usize = 64;

/// Что означает имя в текущем месте кода.
pub(super) enum Found {
    Slot(Slot),
    Value(Value),
    Code(Rc<Code>, Option<Object>),
    /// Окно формы, код которой выполняется.
    Face(Rc<dyn Foreign>),
    /// Другой модуль проекта.
    Unit(usize),
    Library(&'static Function),
    /// Имя знает, может быть, хозяин.
    Unknown,
}

impl Machine<'_> {
    pub(super) fn find(&mut self, name: &Name) -> Result<Found, Break> {
        let module = self.module();
        let frame = self.top();
        if let Some(slot) = frame.locals.get(name) {
            return Ok(Found::Slot(Rc::clone(slot)));
        }
        let me = frame.me.clone();
        if let Some(Object::Instance(own)) = &me
            && let Some(slot) = own.fields.borrow().get(name)
        {
            return Ok(Found::Slot(Rc::clone(slot)));
        }
        if let Some(slot) = self.shared[module].get(name) {
            return Ok(Found::Slot(Rc::clone(slot)));
        }
        let program = Rc::clone(&self.program);
        let unit = &program.units[module];
        if let Some(code) = unit.procedure(name, Access::Call) {
            return Ok(Found::Code(Rc::clone(code), me));
        }
        if let Some(own) = unit.constants.get(name) {
            return self.constant(module, name, own).map(Found::Slot);
        }
        if unit.external.contains(name) {
            return Err(Break::Blocked(name.to_string()));
        }
        let is_function = library::find(name).is_some();
        if !is_function && let Some(face) = self.face(name) {
            return Ok(Found::Face(face));
        }
        // Открытые имена других модулей.
        let own = program.public(module, |unit| {
            (!unit.privates.contains(name)).then_some(())?;
            unit.variables
                .iter()
                .any(|(own, _)| own.name == *name)
                .then_some(())
        });
        if let Some(slot) = own.and_then(|(at, ())| self.shared[at].get(name)) {
            return Ok(Found::Slot(Rc::clone(slot)));
        }
        let own = program.public(module, |unit| {
            unit.open_procedure(name, Access::Call).map(Rc::clone)
        });
        if let Some((_, code)) = own {
            return Ok(Found::Code(code, None));
        }
        let own = program.units.iter().enumerate().find_map(|(at, unit)| {
            let own = unit.constants.get(name)?;
            (at != module && !own.is_private).then_some((at, own))
        });
        if let Some((at, own)) = own {
            return self.constant(at, name, own).map(Found::Slot);
        }
        if program
            .public(module, |own| own.external.contains(name).then_some(()))
            .is_some()
        {
            return Err(Break::Blocked(name.to_string()));
        }
        if let Some(at) = program.find(name) {
            return Ok(Found::Unit(at));
        }
        if &**name == "err" {
            return Ok(Found::Value(Value::Object(Object::Error)));
        }
        if let Some(value) = library::constant(name) {
            return Ok(Found::Value(value));
        }
        Ok(library::find(name).map_or(Found::Unknown, Found::Library))
    }

    /// Постоянная считается при первом обращении.
    pub(super) fn constant(
        &mut self,
        module: usize,
        name: &Name,
        own: &Constant,
    ) -> Result<Slot, Break> {
        if let Some(slot) = self.shared[module].get(name) {
            return Ok(Rc::clone(slot));
        }
        let key = (module, name.clone());
        if self.pending.contains(&key) {
            return Err(Fault::ARGUMENT.about(&**name).into());
        }
        self.pending.push(key);
        let value = self.within(module, |machine| {
            let Some(expr) = &own.value else {
                return Ok(Value::Long(own.offset));
            };
            let value = machine.scalar(expr)?;
            let kind = machine.kind(own.kind.as_ref(), None)?;
            if own.offset == 0 {
                return Ok(value.coerce(&kind, machine.locale)?);
            }
            let sum = value.whole()? + i64::from(own.offset);
            Ok(i32::try_from(sum)
                .map(Value::Long)
                .map_err(|_| Fault::OVERFLOW)?)
        });
        self.pending.pop();
        let slot = slot(Kind::Variant, value?);
        self.shared[module].insert(name.clone(), Rc::clone(&slot));
        Ok(slot)
    }

    /// Тип по записи в коде. `name` нужно правилам `DefInt A-Z`.
    pub(super) fn kind(&self, own: Option<&TypeName>, name: Option<&Name>) -> Result<Kind, Break> {
        let module = self.module();
        let unit = &self.program.units[module];
        let Some(own) = own else {
            let letter = name.and_then(|name| name.chars().next());
            let known = letter.and_then(|letter| {
                let mut own = unit.letters.iter();
                own.find(|(first, last, _)| (*first..=*last).contains(&letter))
            });
            let kind = known.and_then(|(_, _, name)| Kind::of(name));
            return Ok(kind.unwrap_or(Kind::Variant));
        };
        if let Some(size) = own.length {
            return Ok(Kind::Fixed(size));
        }
        if own.is_new {
            return Ok(Kind::New(own.name.clone()));
        }
        if let Some(kind) = Kind::of(&own.name) {
            return Ok(kind);
        }
        let units = || std::iter::once(unit).chain(&self.program.units);
        if units().any(|unit| unit.records.contains_key(&own.name)) {
            return Ok(Kind::Record(own.name.clone()));
        }
        let is_number = units().any(|unit| unit.enumerations.contains_key(&own.name));
        // Перечисления Office начинаются с приставки программы: XlDirection.
        let is_known = ["xl", "wd", "pp", "mso", "vb"].iter().any(|mark| {
            let rest = own.name.strip_prefix(mark);
            rest.is_some_and(|rest| !rest.is_empty())
        });
        if is_number || (is_known && self.program.find(&own.name).is_none()) {
            return Ok(Kind::Long);
        }
        Ok(Kind::Class(own.name.clone()))
    }

    /// Начальное значение переменной этого типа.
    pub(super) fn blank(&mut self, kind: &Kind) -> Result<Value, Break> {
        match kind {
            Kind::Record(name) => self.record(name, 0),
            kind => Ok(kind.blank()),
        }
    }

    fn record(&mut self, name: &Name, depth: usize) -> Result<Value, Break> {
        if depth > MAX_NESTING {
            return Err(Fault::STACK.about(&**name).into());
        }
        let program = Rc::clone(&self.program);
        let module = self.module();
        let own = program.units[module]
            .records
            .get(name)
            .map(|own| (module, &own.0));
        let other = || {
            let mut own = program.units.iter().enumerate();
            own.find_map(|(at, unit)| {
                let (fields, is_private) = unit.records.get(name)?;
                (!is_private).then_some((at, fields))
            })
        };
        let (at, fields) = own.or_else(other).ok_or(Fault::TYPE)?;
        let fields = self.within(at, |machine| {
            let mut output = Vec::with_capacity(fields.len());
            for field in fields {
                let kind = machine.kind(field.kind.as_ref(), None)?;
                let blank = match &kind {
                    Kind::Record(name) => machine.record(name, depth + 1)?,
                    kind => kind.blank(),
                };
                let (kind, value) = machine.array(field, kind, blank)?;
                output.push((field.name.clone(), kind, value));
            }
            Ok(output)
        })?;
        Ok(Value::Record(Rc::new(Record::new(name.clone(), fields))))
    }

    /// Превращает переменную с границами в массив.
    fn array(&mut self, own: &Variable, kind: Kind, blank: Value) -> Result<(Kind, Value), Break> {
        let Some(bounds) = &own.bounds else {
            return Ok((kind, blank));
        };
        let mut array = Array::empty(kind.clone());
        if !bounds.is_empty() {
            let bounds = self.bounds(bounds)?;
            array = Array::new(kind.clone(), bounds, &blank)?;
            array.is_dynamic = false;
        }
        Ok((Kind::Array(Box::new(kind)), Value::Array(Rc::new(array))))
    }

    /// Переменная по объявлению.
    pub(super) fn declared(&mut self, own: &Variable) -> Result<Slot, Break> {
        let kind = self.kind(own.kind.as_ref(), Some(&own.name))?;
        let blank = self.blank(&kind)?;
        let (kind, value) = self.array(own, kind, blank)?;
        self.check_memory(0)?;
        Ok(slot(kind, value))
    }

    /// Переменные модуля или класса.
    pub(super) fn fields(&mut self, module: usize) -> Result<HashMap<Name, Slot>, Break> {
        let program = Rc::clone(&self.program);
        self.within(module, |machine| {
            let own = program.units[module].variables.iter();
            own.map(|(own, _)| Ok((own.name.clone(), machine.declared(own)?)))
                .collect()
        })
    }

    /// Новый объект: класс проекта, коллекция или объект хозяина.
    pub(crate) fn create(&mut self, class: &str) -> Result<Value, Break> {
        self.check_memory(0)?;
        let class = class.to_lowercase();
        let program = Rc::clone(&self.program);
        if let Some(at) = program.find(&class)
            && matches!(program.units[at].kind, SourceKind::Class | SourceKind::Form)
        {
            let own = self.instance(at)?;
            self.initialize(&own)?;
            return Ok(Value::Object(Object::Instance(own)));
        }
        let object = match class.as_str() {
            "collection" => Object::Collection(Rc::<std::cell::RefCell<Collection>>::default()),
            "dictionary" | "scripting.dictionary" => {
                Object::Dictionary(Rc::<std::cell::RefCell<Dictionary>>::default())
            }
            "regexp" | "vbscript.regexp" | "vbscript.regexp.5.5" => Object::Pattern(Rc::default()),
            _ => {
                let own = self.host.create(&class);
                return own.ok_or_else(|| Fault::CREATE.about(class).into());
            }
        };
        Ok(Value::Object(object))
    }
}
