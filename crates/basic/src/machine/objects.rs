//! Члены объектов.

use std::rc::Rc;

use super::place::{Index, Spot};
use super::{Break, Machine, Passed};
use crate::fault::{Fault, Message};
use crate::program::Access;
use crate::syntax::{Expr, Name};
use crate::value::{Instance, Object, Value};

/// Аргументы, разложенные по именам параметров.
fn arranged<const N: usize>(names: [&str; N], passed: Vec<Passed>) -> Result<[Value; N], Fault> {
    let mut output = [const { Value::Missing }; N];
    for (at, own) in passed.into_iter().enumerate() {
        let at = match &own.name {
            Some(name) => {
                let found = names.iter().position(|own| *own == &**name);
                found.ok_or_else(|| Fault::NAMED.about(&**name))?
            }
            None => at,
        };
        *output.get_mut(at).ok_or(Fault::COUNT)? = own.value;
    }
    Ok(output)
}

fn required(value: Value) -> Result<Value, Fault> {
    match value {
        Value::Missing => Err(Fault::OPTIONAL),
        value => Ok(value),
    }
}

impl Machine<'_> {
    /// Обращение к объекту без имени члена: `Коллекция(1)`.
    pub(super) fn default(&mut self, base: &Value, passed: Vec<Passed>) -> Result<Value, Break> {
        match base {
            Value::Object(object) => {
                let name = match object {
                    Object::Collection(_) | Object::Dictionary(_) | Object::Pattern(_) => "item",
                    _ => "",
                };
                self.member(object, &name.into(), passed)
            }
            Value::Null => Err(Fault::NULL.into()),
            _ => Err(Fault::TYPE.into()),
        }
    }

    pub(crate) fn member(
        &mut self,
        object: &Object,
        name: &Name,
        passed: Vec<Passed>,
    ) -> Result<Value, Break> {
        self.tick()?;
        match object {
            Object::Nothing => Err(Fault::OBJECT.about(&**name).into()),
            Object::Instance(own) => self.of_instance(own, name, passed),
            Object::Collection(own) => Ok(match &**name {
                "item" => {
                    let [at] = arranged(["index"], passed)?;
                    let at = self.plain(required(at)?)?;
                    own.borrow().item(&at)?
                }
                "count" => Value::count(own.borrow().len()),
                "add" => {
                    let names = ["item", "key", "before", "after"];
                    let [item, key, before, after] = arranged(names, passed)?;
                    let key = match key {
                        Value::Missing => None,
                        Value::Text(own) => Some(own),
                        _ => return Err(Fault::TYPE.into()),
                    };
                    let place = match (before, after) {
                        (Value::Missing, Value::Missing) => None,
                        (at, Value::Missing) => Some(own.borrow().position(&at)?),
                        (_, at) => Some(own.borrow().position(&at)? + 1),
                    };
                    let item = required(item)?;
                    own.borrow_mut().add(item, key.as_deref(), place)?;
                    self.check_memory(0)?;
                    Value::Empty
                }
                "remove" => {
                    let [at] = arranged(["index"], passed)?;
                    let at = self.plain(required(at)?)?;
                    own.borrow_mut().remove(&at)?;
                    Value::Empty
                }
                _ => return Err(Fault::MEMBER.about(&**name).into()),
            }),
            Object::Dictionary(_) => self.of_dictionary(object, name, passed),
            Object::Pattern(own) => {
                let mut values = Vec::with_capacity(passed.len());
                for one in passed {
                    values.push(self.plain(one.value)?);
                }
                Ok(own.member(name, &values, self.locale)?)
            }
            Object::Error => self.of_error(name, passed),
            Object::Foreign(own) => {
                // Вызов процедуры по имени понимает только сам исполнитель.
                if &**name == "run" && own.class() == "Application" {
                    let mut passed = passed.into_iter();
                    let first = passed.next().ok_or(Fault::OPTIONAL)?;
                    let macro_name = self.plain(first.value)?.to_text(self.locale)?;
                    return self.run_named(&macro_name, passed.collect());
                }
                Ok(self.host.call(own, name, &Self::given(passed))?)
            }
        }
    }

    fn of_instance(
        &mut self,
        own: &Rc<Instance>,
        name: &Name,
        passed: Vec<Passed>,
    ) -> Result<Value, Break> {
        let program = Rc::clone(&self.program);
        let unit = &program.units[own.module];
        let slot = own.fields.borrow().get(name).cloned();
        if let Some(slot) = slot.filter(|_| !unit.privates.contains(name)) {
            let value = self.read(&Spot::Slot(Rc::clone(&slot)))?;
            if passed.is_empty() {
                return Ok(value);
            }
            if let Value::Array(_) = value {
                let mut at = Vec::with_capacity(passed.len());
                for one in passed {
                    at.push(self.plain(one.value)?.long(self.locale)?);
                }
                return self.read(&Spot::Slot(slot).deeper(Index::At(at)));
            }
            return self.default(&value, passed);
        }
        let code = unit.open_procedure(name, Access::Call);
        let code = code.or_else(|| interface(unit, name, Access::Call));
        let Some(code) = code else {
            return match &own.face {
                Some(face) => self.of_face(&Rc::clone(face), name, passed),
                None => Err(Fault::MEMBER.about(&**name).into()),
            };
        };
        self.invoke(code, Some(Object::Instance(Rc::clone(own))), passed)
    }

    fn of_dictionary(
        &mut self,
        object: &Object,
        name: &Name,
        passed: Vec<Passed>,
    ) -> Result<Value, Break> {
        let Object::Dictionary(own) = object else {
            return Err(Fault::OBJECT.into());
        };
        let list = |items: Vec<Value>| {
            let array = crate::value::Array::list(crate::value::Kind::Variant, 0, items);
            Value::Array(Rc::new(array))
        };
        Ok(match &**name {
            "item" => {
                let [key] = arranged(["key"], passed)?;
                let key = self.key(key)?;
                let known = own.borrow().get(&key)?;
                match known {
                    Some(value) => value,
                    None => {
                        // Чтение незнакомого ключа его добавляет.
                        own.borrow_mut().set(key, Value::Empty)?;
                        Value::Empty
                    }
                }
            }
            "exists" => {
                let [key] = arranged(["key"], passed)?;
                let key = self.key(key)?;
                Value::Boolean(own.borrow().has(&key)?)
            }
            "add" => {
                let [key, item] = arranged(["key", "item"], passed)?;
                let (key, item) = (self.key(key)?, required(item)?);
                if own.borrow().has(&key)? {
                    return Err(Fault::KEY.into());
                }
                own.borrow_mut().set(key, item)?;
                self.check_memory(0)?;
                Value::Empty
            }
            "remove" => {
                let [key] = arranged(["key"], passed)?;
                let key = self.key(key)?;
                own.borrow_mut().remove(&key)?;
                Value::Empty
            }
            "removeall" => {
                own.borrow_mut().clear();
                Value::Empty
            }
            "count" => Value::count(own.borrow().len()),
            // `Словарь.Keys(0)` — элемент списка ключей.
            "keys" | "items" => {
                let items = match &**name {
                    "keys" => own.borrow().keys(),
                    _ => own.borrow().values(),
                };
                let [at] = arranged(["index"], passed)?;
                match at {
                    Value::Missing => list(items),
                    at => {
                        let at = usize::try_from(at.whole()?).map_err(|_| Fault::SUBSCRIPT)?;
                        items.into_iter().nth(at).ok_or(Fault::SUBSCRIPT)?
                    }
                }
            }
            "comparemode" => Value::Long(i32::from(own.borrow().ignores_case)),
            _ => return Err(Fault::MEMBER.about(&**name).into()),
        })
    }

    /// Объект хозяина в роли ключа берёт своё значение, иначе один и тот же
    /// диапазон давал бы разные ключи.
    fn key(&mut self, key: Value) -> Result<Value, Break> {
        match required(key)? {
            own @ Value::Object(Object::Foreign(_)) => self.plain(own),
            own => Ok(own),
        }
    }

    fn of_error(&mut self, name: &Name, passed: Vec<Passed>) -> Result<Value, Break> {
        use ro_i18n::Localize as _;
        let language = self.locale.language;
        Ok(match &**name {
            "" | "number" => Value::Long(self.error.number),
            "description" => match self.error.number {
                0 => Value::from(""),
                _ => Value::text(self.error.localize(language)),
            },
            "source" => Value::text(self.error.source.clone().unwrap_or_default()),
            "helpfile" => Value::from(""),
            "helpcontext" | "lastdllerror" => Value::Long(0),
            "clear" => {
                self.error = Self::NO_ERROR;
                Value::Empty
            }
            "raise" => {
                let names = ["number", "source", "description", "helpfile", "helpcontext"];
                let [number, source, text, ..] = arranged(names, passed)?;
                let mut fault = Fault::of(self.plain(required(number)?)?.long(self.locale)?);
                if !matches!(source, Value::Missing) {
                    fault.source = Some(source.to_text(self.locale)?.to_string());
                }
                if !matches!(text, Value::Missing) {
                    fault.text = Message::Own(self.plain(text)?.to_text(self.locale)?.to_string());
                }
                return Err(fault.into());
            }
            _ => return Err(Fault::MEMBER.about(&**name).into()),
        })
    }

    pub(crate) fn set_member(
        &mut self,
        object: &Object,
        name: &Name,
        passed: Vec<Passed>,
        value: Value,
        is_set: bool,
    ) -> Result<(), Break> {
        self.tick()?;
        match object {
            Object::Nothing => return Err(Fault::OBJECT.about(&**name).into()),
            Object::Foreign(own) => self.host.set(own, name, &Self::given(passed), value)?,
            Object::Instance(own) => return self.set_instance(own, name, passed, (value, is_set)),
            Object::Dictionary(own) => match &**name {
                "" | "item" => {
                    let [key] = arranged(["key"], passed)?;
                    let key = self.key(key)?;
                    own.borrow_mut().set(key, value)?;
                    self.check_memory(0)?;
                }
                "key" => {
                    let [key] = arranged(["key"], passed)?;
                    let key = self.key(key)?;
                    own.borrow_mut().rename(&key, value)?;
                }
                "comparemode" if own.borrow().len() == 0 => {
                    own.borrow_mut().ignores_case = value.whole()? != 0;
                }
                _ => return Err(Fault::MEMBER.about(&**name).into()),
            },
            Object::Pattern(own) => own.set(name, &value, self.locale)?,
            Object::Error => match &**name {
                "" | "number" => self.error = Fault::of(value.long(self.locale)?),
                "description" => {
                    self.error.text = Message::Own(value.to_text(self.locale)?.to_string());
                }
                "source" => {
                    self.error.source = Some(value.to_text(self.locale)?.to_string());
                }
                _ => return Err(Fault::MEMBER.about(&**name).into()),
            },
            Object::Collection(_) => return Err(Fault::MEMBER.about(&**name).into()),
        }
        Ok(())
    }

    fn set_instance(
        &mut self,
        own: &Rc<Instance>,
        name: &Name,
        mut passed: Vec<Passed>,
        (value, is_set): (Value, bool),
    ) -> Result<(), Break> {
        let program = Rc::clone(&self.program);
        let unit = &program.units[own.module];
        let slot = own.fields.borrow().get(name).cloned();
        if let Some(slot) = slot.filter(|_| !unit.privates.contains(name)) {
            let mut spot = Spot::Slot(slot);
            if !passed.is_empty() {
                let mut at = Vec::with_capacity(passed.len());
                for one in passed {
                    at.push(self.plain(one.value)?.long(self.locale)?);
                }
                spot = spot.deeper(Index::At(at));
            }
            return self.write(&spot, value);
        }
        let access = if is_set { Access::Set } else { Access::Let };
        let code = unit.open_procedure(name, access);
        let code = code.or_else(|| interface(unit, name, access));
        let Some(code) = code else {
            return match &own.face {
                Some(face) => Ok(self.host.set(face, name, &Self::given(passed), value)?),
                None => Err(Fault::MEMBER.about(&**name).into()),
            };
        };
        passed.push(Passed::value(value));
        self.invoke(code, Some(Object::Instance(Rc::clone(own))), passed)?;
        Ok(())
    }

    /// Элементы для `For Each`.
    pub(super) fn items(&mut self, source: &Expr) -> Result<Vec<Value>, Break> {
        let items = match self.evaluate(source)? {
            Value::Array(own) => own.items().to_vec(),
            Value::Object(object) => match object {
                Object::Collection(own) => own.borrow().values().cloned().collect(),
                Object::Dictionary(own) => own.borrow().keys(),
                Object::Pattern(own) => own.items(),
                Object::Foreign(own) => self.host.items(&own)?,
                Object::Nothing => return Err(Fault::OBJECT.into()),
                Object::Instance(_) | Object::Error => return Err(Fault::MEMBER.into()),
            },
            _ => return Err(Fault::TYPE.into()),
        };
        self.check_memory(items.len() * size_of::<Value>())?;
        Ok(items)
    }
}

/// Член, объявленный через `Implements`: `ИмяИнтерфейса_Член`.
fn interface<'u>(
    unit: &'u crate::program::Unit,
    name: &str,
    access: Access,
) -> Option<&'u Rc<crate::program::Code>> {
    let mut own = unit.interfaces.iter();
    own.find_map(|interface| unit.procedure(&format!("{interface}_{name}"), access))
}
