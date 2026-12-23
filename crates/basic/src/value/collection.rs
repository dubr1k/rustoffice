//! `Collection` и `Dictionary`.

use std::collections::HashMap;
use std::rc::Rc;

use super::meter::{Charge, discard};
use super::{Text, Value};
use crate::fault::Fault;

/// Запись коллекции: ключ необязателен.
#[derive(Debug)]
struct Item {
    key: Option<Rc<str>>,
    value: Value,
    _charge: Charge,
}

/// Список с ключами. Ключи не различают регистр.
#[derive(Debug, Default)]
pub struct Collection {
    items: Vec<Item>,
}

impl Collection {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.items.iter().map(|own| &own.value)
    }

    fn find(&self, key: &str) -> Option<usize> {
        let key = key.to_lowercase();
        let is_own = |own: &Item| own.key.as_deref() == Some(&*key);
        self.items.iter().position(is_own)
    }

    /// Место по номеру с единицы или ключу.
    pub(crate) fn position(&self, at: &Value) -> Result<usize, Fault> {
        if let Value::Text(key) = at {
            return self.find(key).ok_or(Fault::ARGUMENT);
        }
        let number = at.whole()?;
        let index = usize::try_from(number - 1).ok();
        index
            .filter(|index| *index < self.items.len())
            .ok_or(Fault::SUBSCRIPT)
    }

    pub(crate) fn item(&self, at: &Value) -> Result<Value, Fault> {
        Ok(self.items[self.position(at)?].value.clone())
    }

    /// `place` — куда вставить, `None` ставит в конец.
    pub(crate) fn add(
        &mut self,
        value: Value,
        key: Option<&str>,
        place: Option<usize>,
    ) -> Result<(), Fault> {
        if key.is_some_and(|key| self.find(key).is_some()) {
            return Err(Fault::KEY);
        }
        let item = Item {
            key: key.map(|key| key.to_lowercase().into()),
            value,
            _charge: Charge::new(size_of::<Item>() + key.map_or(0, str::len)),
        };
        let place = place.unwrap_or(self.items.len()).min(self.items.len());
        self.items.insert(place, item);
        Ok(())
    }

    pub(crate) fn remove(&mut self, at: &Value) -> Result<(), Fault> {
        let place = self.position(at)?;
        self.items.remove(place);
        Ok(())
    }
}

impl Drop for Collection {
    fn drop(&mut self) {
        discard(self.items.drain(..).map(|own| own.value));
    }
}

/// `Scripting.Dictionary`: порядок добавления сохраняется.
#[derive(Debug, Default)]
pub struct Dictionary {
    /// Удалённые записи остаются пустыми, пока их не станет больше живых.
    items: Vec<Option<(Value, Value, Charge)>>,
    places: HashMap<Rc<str>, usize>,
    pub(crate) ignores_case: bool,
}

impl Dictionary {
    /// Число 1 и строка «1» — разные ключи.
    fn key(&self, key: &Value) -> Result<Rc<str>, Fault> {
        Ok(match key {
            Value::Text(text) if self.ignores_case => format!("t{}", text.to_lowercase()).into(),
            Value::Text(text) => format!("t{}", &**text).into(),
            Value::Object(object) => format!("o{}", object.identity()).into(),
            Value::Array(_) | Value::Record(_) | Value::Null => return Err(Fault::ARGUMENT),
            other => format!("n{}", other.number()?).into(),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.places.len()
    }

    pub(crate) fn keys(&self) -> Vec<Value> {
        let own = self.items.iter().flatten();
        own.map(|(key, ..)| key.clone()).collect()
    }

    pub(crate) fn values(&self) -> Vec<Value> {
        let own = self.items.iter().flatten();
        own.map(|(_, value, _)| value.clone()).collect()
    }

    pub(crate) fn has(&self, key: &Value) -> Result<bool, Fault> {
        Ok(self.places.contains_key(&self.key(key)?))
    }

    pub(crate) fn get(&self, key: &Value) -> Result<Option<Value>, Fault> {
        let place = self.places.get(&self.key(key)?);
        let item = place.and_then(|place| self.items[*place].as_ref());
        Ok(item.map(|(_, value, _)| value.clone()))
    }

    pub(crate) fn set(&mut self, key: Value, value: Value) -> Result<(), Fault> {
        let own = self.key(&key)?;
        if let Some(item) = self
            .places
            .get(&own)
            .and_then(|at| self.items[*at].as_mut())
        {
            item.1 = value;
            return Ok(());
        }
        let charge = Charge::new(own.len() + 128);
        self.places.insert(own, self.items.len());
        self.items.push(Some((key, value, charge)));
        Ok(())
    }

    pub(crate) fn remove(&mut self, key: &Value) -> Result<(), Fault> {
        let place = self.places.remove(&self.key(key)?);
        self.items[place.ok_or(Fault::ELEMENT)?] = None;
        if self.items.len() > 32 && self.items.len() > self.places.len() * 2 {
            let mut left = vec![0; self.items.len()];
            let mut count = 0;
            for (item, place) in self.items.iter().zip(&mut left) {
                *place = count;
                count += usize::from(item.is_some());
            }
            self.items.retain(Option::is_some);
            self.places
                .values_mut()
                .for_each(|place| *place = left[*place]);
        }
        Ok(())
    }

    pub(crate) fn clear(&mut self) {
        self.places.clear();
        let own = std::mem::take(&mut self.items).into_iter().flatten();
        discard(own.flat_map(|(key, value, _)| [key, value]));
    }

    /// Текст ключа нужен сообщениям об ошибках.
    pub(crate) fn rename(&mut self, from: &Value, to: Value) -> Result<(), Fault> {
        let next = self.key(&to)?;
        if self.places.contains_key(&next) {
            return Err(Fault::KEY);
        }
        let place = self.places.remove(&self.key(from)?).ok_or(Fault::ELEMENT)?;
        if let Some(item) = &mut self.items[place] {
            item.0 = to;
        }
        self.places.insert(next, place);
        Ok(())
    }
}

impl Drop for Dictionary {
    fn drop(&mut self) {
        self.clear();
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(Text::from(text))
    }
}
