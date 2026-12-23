//! События: `RaiseEvent`, `WithEvents`, действия в формах и правки документа.

use std::rc::{Rc, Weak};

use super::forms::Closing;
use super::place::Spot;
use super::{Break, Machine, Passed};
use crate::event::{Event, News};
use crate::program::Access;
use crate::syntax::{Argument, Name};
use crate::value::{Foreign, Instance, Kind, Object, Slot, Value, slot};

/// Глубже события не вызывают новых. Так же поступает Excel: обработчик, который
/// меняет соседнюю ячейку, иначе не закончил бы работу никогда.
const MAX_REACTIONS: usize = 100;

/// Экземпляр, который слушает объект хозяина, и имя его переменной.
pub(super) struct Watcher {
    source: Rc<dyn Foreign>,
    listener: Weak<Instance>,
    variable: Name,
}

impl Machine<'_> {
    /// Сообщает о событии всем, кто держит этот объект в `WithEvents`.
    pub(super) fn raise(&mut self, name: &Name, arguments: &[Argument]) -> Result<(), Break> {
        let Some(Object::Instance(source)) = self.top().me.clone() else {
            return Ok(());
        };
        let listeners: Vec<(Rc<Instance>, Name)> = {
            let mut own = source.listeners.borrow_mut();
            own.retain(|(listener, _)| listener.strong_count() > 0);
            let alive = own.iter();
            alive
                .filter_map(|(listener, name)| Some((listener.upgrade()?, name.clone())))
                .collect()
        };
        for (listener, variable) in listeners {
            // Переменная могла с тех пор получить другой объект.
            let slot = listener.fields.borrow().get(&variable).cloned();
            let is_same = slot.is_some_and(|slot: Slot| {
                matches!(&*slot.value.borrow(), Value::Object(Object::Instance(own))
                    if Rc::ptr_eq(own, &source))
            });
            let unit = &self.program.units[listener.module];
            let handler = unit.procedure(&format!("{variable}_{name}"), Access::Call);
            if let Some(code) = handler.cloned().filter(|_| is_same) {
                let passed = self.passed(arguments)?;
                self.invoke(&code, Some(Object::Instance(listener)), passed)?;
            }
        }
        Ok(())
    }

    /// Вызывает обработчики события хозяина: сначала в модуле объекта, потом у
    /// тех, кто объект слушает. Возвращает аргументы после обработчиков.
    pub(super) fn signal(&mut self, event: &Event) -> Result<Vec<Value>, Break> {
        let given = event.given.iter().cloned();
        let slots: Vec<Slot> = given.map(|own| slot(Kind::Variant, own)).collect();
        let passed = || {
            let own = slots.iter().map(|own| Passed {
                name: None,
                value: own.value.borrow().clone(),
                spot: Some(Spot::Slot(Rc::clone(own))),
            });
            own.collect::<Vec<_>>()
        };
        let program = Rc::clone(&self.program);
        let handler = format!("{}_{}", event.prefix, event.name);
        let owners: Vec<(usize, Object)> = match self.form(&event.owner) {
            Some(own) => vec![(own.module, Object::Instance(own))],
            None => {
                let own = self.objects.iter().enumerate();
                let own = own.filter_map(|(at, own)| match own {
                    Some(Object::Foreign(own)) if own.is_same(&*event.owner) => {
                        Some((at, Object::Foreign(Rc::clone(own))))
                    }
                    _ => None,
                });
                own.collect()
            }
        };
        for (at, me) in owners {
            if let Some(code) = program.units[at].procedure(&handler, Access::Call) {
                self.invoke(code, Some(me), passed())?;
            }
        }
        let watchers = self.watchers.iter();
        let watchers = watchers.filter(|own| own.source.is_same(&*event.source));
        let watchers: Vec<(Rc<Instance>, Name)> = watchers
            .filter_map(|own| Some((own.listener.upgrade()?, own.variable.clone())))
            .collect();
        for (listener, variable) in watchers {
            // Переменная могла с тех пор получить другой объект.
            let known = listener.fields.borrow().get(&variable).cloned();
            let is_same = known.is_some_and(|own| {
                matches!(&*own.value.borrow(), Value::Object(Object::Foreign(own))
                    if own.is_same(&*event.source))
            });
            let handler = format!("{variable}_{}", event.name);
            let code = program.units[listener.module].procedure(&handler, Access::Call);
            if let Some(code) = code.filter(|_| is_same) {
                self.invoke(code, Some(Object::Instance(listener)), passed())?;
            }
        }
        Ok(slots.iter().map(|own| own.value.borrow().clone()).collect())
    }

    /// Отвечает на всё, что накопилось у хозяина.
    pub(super) fn drain(&mut self) -> Result<(), Break> {
        let Some(first) = self.host.news() else {
            return Ok(());
        };
        if self.reactions >= MAX_REACTIONS {
            while self.host.news().is_some() {}
            return Ok(());
        }
        self.reactions += 1;
        let done = self.answer_all(first);
        self.reactions -= 1;
        done
    }

    /// Обработчик может вызвать свои события: они идут раньше оставшихся.
    fn answer_all(&mut self, first: News) -> Result<(), Break> {
        let mut next = Some(first);
        while let Some(first) = next {
            let mut all = vec![first];
            while let Some(next) = self.host.news() {
                all.push(next);
            }
            for news in all {
                self.answer(news)?;
            }
            next = self.host.news();
        }
        Ok(())
    }

    pub(super) fn answer(&mut self, news: News) -> Result<(), Break> {
        match news {
            News::Event(event) => {
                self.signal(&event)?;
            }
            News::Closing(face) => {
                if let Some(own) = self.form(&face) {
                    self.unload(&own, Closing::ByUser)?;
                }
            }
        }
        self.farewell()
    }

    /// Подписывает экземпляр на объект, который попал в его переменную
    /// `WithEvents`.
    pub(super) fn listen(&mut self, name: &Name, value: &Value) {
        let Value::Object(source) = value else {
            return;
        };
        let Some(Object::Instance(listener)) = self.top().me.clone() else {
            return;
        };
        let unit = &self.program.units[listener.module];
        let mut own = unit.variables.iter();
        if !own.any(|(own, _)| own.has_events && own.name == *name) {
            return;
        }
        let source = match source {
            Object::Instance(own) => own,
            Object::Foreign(own) => {
                let is_known = |known: &Watcher| {
                    known.listener.ptr_eq(&Rc::downgrade(&listener)) && known.variable == *name
                };
                // Прежний объект эта переменная больше не слушает.
                self.watchers
                    .retain(|own| own.listener.strong_count() > 0 && !is_known(own));
                self.watchers.push(Watcher {
                    source: Rc::clone(own),
                    listener: Rc::downgrade(&listener),
                    variable: name.clone(),
                });
                return;
            }
            _ => return,
        };
        let entry = (Rc::downgrade(&listener), name.clone());
        let mut known = source.listeners.borrow_mut();
        let is_known = known
            .iter()
            .any(|(own, name)| own.ptr_eq(&entry.0) && *name == entry.1);
        if !is_known {
            known.push(entry);
        }
    }
}
