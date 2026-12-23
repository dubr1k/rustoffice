//! Места, куда можно записать значение: переменная, элемент массива, поле
//! записи.

use std::rc::Rc;

use super::{Break, Machine};
use crate::fault::Fault;
use crate::syntax::Name;
use crate::value::{Kind, Object, Slot, Value};

#[derive(Clone)]
pub(crate) enum Spot {
    Slot(Slot),
    /// Путь внутри переменной.
    Path(Slot, Vec<Index>),
    /// Готовое значение, записывать некуда.
    Value(Value),
}

#[derive(Clone)]
pub(crate) enum Index {
    At(Vec<i32>),
    Field(Name),
}

impl Spot {
    pub(super) fn deeper(self, index: Index) -> Self {
        match self {
            Self::Slot(slot) => Self::Path(slot, vec![index]),
            Self::Path(slot, mut path) => {
                path.push(index);
                Self::Path(slot, path)
            }
            // Часть готового значения тоже готова: путь по ней короткий.
            Self::Value(value) => {
                let slot = crate::value::slot(Kind::Variant, value);
                Self::Path(slot, vec![index])
            }
        }
    }
}

fn walk<'v>(mut value: &'v Value, path: &[Index]) -> Result<&'v Value, Fault> {
    for index in path {
        value = match (value, index) {
            (Value::Array(own), Index::At(at)) => own.get(at)?,
            (Value::Record(own), Index::Field(name)) => own
                .field(name)
                .ok_or_else(|| Fault::MEMBER.about(&**name))?,
            _ => return Err(Fault::TYPE),
        };
    }
    Ok(value)
}

/// Место для записи и его тип. Общее значение перед правкой копируется.
fn walk_mut<'v>(
    mut value: &'v mut Value,
    mut kind: Kind,
    path: &[Index],
) -> Result<(&'v mut Value, Kind), Fault> {
    for index in path {
        (value, kind) = match (value, index) {
            (Value::Array(own), Index::At(at)) => {
                let own = Rc::make_mut(own);
                let kind = own.kind.clone();
                (own.get_mut(at)?, kind)
            }
            (Value::Record(own), Index::Field(name)) => {
                let mut fields = Rc::make_mut(own).fields.iter_mut();
                let found = fields.find(|(own, ..)| own == name);
                let (_, kind, value) = found.ok_or_else(|| Fault::MEMBER.about(&**name))?;
                (value, kind.clone())
            }
            _ => return Err(Fault::TYPE),
        };
    }
    Ok((value, kind))
}

impl Machine<'_> {
    /// Значение места. `As New` создаёт объект при первом обращении.
    pub(super) fn read(&mut self, spot: &Spot) -> Result<Value, Break> {
        let (slot, path) = match spot {
            Spot::Value(own) => return Ok(own.clone()),
            Spot::Slot(slot) => (slot, &[][..]),
            Spot::Path(slot, path) => (slot, &path[..]),
        };
        let value = walk(&slot.value.borrow(), path)?.clone();
        if let (Kind::New(class), Value::Object(Object::Nothing), []) = (&slot.kind, &value, path) {
            let object = self.create(class)?;
            *slot.value.borrow_mut() = object.clone();
            return Ok(object);
        }
        Ok(value)
    }

    /// Работает с местом напрямую, без копии значения.
    pub(super) fn change<T>(
        &mut self,
        spot: &Spot,
        change: impl FnOnce(&mut Value, &Kind) -> Result<T, Fault>,
    ) -> Result<T, Break> {
        let (slot, path) = match spot {
            Spot::Value(_) => return Err(Fault::COUNT.into()),
            Spot::Slot(slot) => (slot, &[][..]),
            Spot::Path(slot, path) => (slot, &path[..]),
        };
        let mut value = slot.value.borrow_mut();
        let (value, kind) = walk_mut(&mut value, slot.kind.clone(), path)?;
        Ok(change(value, &kind)?)
    }

    /// Записывает уже подготовленное значение, приводя его к типу места.
    pub(super) fn write(&mut self, spot: &Spot, value: Value) -> Result<(), Break> {
        let locale = self.locale;
        // Прежнее значение освобождается после записи: его объекты могли бы
        // обратиться к той же переменной.
        let old = self.change(spot, |own, kind| {
            // Массив с границами в объявлении целиком не присваивается.
            if let Value::Array(array) = own
                && !array.is_dynamic
            {
                return Err(Fault::LOCKED);
            }
            let mut value = value.coerce(kind, locale)?;
            if let Value::Array(array) = &mut value
                && !array.is_dynamic
            {
                Rc::make_mut(array).is_dynamic = true;
            }
            Ok(std::mem::replace(own, value))
        })?;
        drop(old);
        Ok(())
    }
}
