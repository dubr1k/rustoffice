//! Формы: экземпляр под именем формы, показ и закрытие.
//!
//! Форма — это класс, у которого есть окно. Окном владеет хозяин, код формы
//! отвечает на события, которые хозяин складывает в очередь.

use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use super::{Break, Machine, Passed};
use crate::event::Event;
use crate::fault::Fault;
use crate::program::{Access, SourceKind};
use crate::syntax::Name;
use crate::value::{Foreign, Instance, Object, Value};

/// Почему форма закрывается — второй аргумент `QueryClose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closing {
    ByUser = 0,
    ByCode = 1,
}

impl Machine<'_> {
    /// Объект модуля. Форма появляется при первом обращении к её имени.
    pub(super) fn object(&mut self, module: usize) -> Result<Option<Object>, Break> {
        if self.objects[module].is_none() && self.program.units[module].kind == SourceKind::Form {
            let own = self.instance(module)?;
            // Код начальной настройки уже обращается к форме по имени.
            self.objects[module] = Some(Object::Instance(Rc::clone(&own)));
            self.initialize(&own)?;
        }
        Ok(self.objects[module].clone())
    }

    /// Экземпляр класса или формы, код которого ещё не выполнялся.
    pub(super) fn instance(&mut self, module: usize) -> Result<Rc<Instance>, Break> {
        let program = Rc::clone(&self.program);
        let unit = &program.units[module];
        let face = match unit.kind {
            SourceKind::Form => {
                let face = self.host.form(&unit.title)?;
                Some(face.ok_or_else(|| Fault::CREATE.about(&*unit.title))?)
            }
            _ => None,
        };
        let fields = self.fields(module)?;
        let own = Rc::new(Instance::new(Rc::clone(&unit.title), module, fields, face));
        if own.face.is_some() {
            self.forms.retain(|own| own.strong_count() > 0);
            self.forms.push(Rc::downgrade(&own));
        }
        Ok(own)
    }

    /// `Class_Initialize` или `UserForm_Initialize`.
    pub(super) fn initialize(&mut self, own: &Rc<Instance>) -> Result<(), Break> {
        let program = Rc::clone(&self.program);
        let unit = &program.units[own.module];
        let (start, end) = match unit.kind {
            SourceKind::Form => ("userform_initialize", "userform_terminate"),
            _ => ("class_initialize", "class_terminate"),
        };
        if let Some(code) = unit.procedure(start, Access::Call) {
            let me = Object::Instance(Rc::clone(own));
            self.invoke(code, Some(me), Vec::new())?;
        }
        own.has_end.set(unit.procedure(end, Access::Call).is_some());
        Ok(())
    }

    /// Окно формы, код которой выполняется, если имя относится к нему.
    pub(super) fn face(&self, name: &Name) -> Option<Rc<dyn Foreign>> {
        let me = self.frames.last()?.me.as_ref();
        let Some(Object::Instance(own)) = me else {
            return None;
        };
        let face = own.face.as_ref()?;
        self.host.has_member(face, name).then(|| Rc::clone(face))
    }

    /// Свойство или метод окна. Показ ведёт исполнитель: пока форма открыта,
    /// работают обработчики.
    pub(super) fn of_face(
        &mut self,
        face: &Rc<dyn Foreign>,
        name: &Name,
        passed: Vec<Passed>,
    ) -> Result<Value, Break> {
        if &**name != "show" {
            return Ok(self.host.call(face, name, &Self::given(passed))?);
        }
        // `Show vbModeless` продолжает код сразу.
        let is_modal = match passed.into_iter().next() {
            Some(own) if !matches!(own.value, Value::Missing) => {
                self.plain(own.value)?.truth(self.locale)?
            }
            _ => true,
        };
        if self.host.is_shown(face) && is_modal {
            return Err(Fault::ARGUMENT.about(&**name).into());
        }
        let given = [crate::Given {
            name: None,
            value: Value::Boolean(is_modal),
        }];
        self.host.call(face, name, &given)?;
        match is_modal {
            true => self.serve(Some(face))?,
            false => self.drain()?,
        }
        Ok(Value::Empty)
    }

    /// Закрывает форму. Обработчик `QueryClose` может отказаться.
    pub(super) fn unload(&mut self, own: &Rc<Instance>, why: Closing) -> Result<(), Break> {
        let Some(face) = own.face.clone() else {
            return Err(Fault::TYPE.into());
        };
        let event = Event {
            owner: Rc::clone(&face),
            prefix: "userform".to_owned(),
            source: Rc::clone(&face),
            name: "queryclose",
            given: vec![Value::Integer(0), Value::Integer(why as i16)],
        };
        let answer = self.signal(&event)?;
        let is_refused = match answer.first() {
            Some(own) => own.truth(self.locale)?,
            None => false,
        };
        if is_refused {
            return Ok(());
        }
        self.host.call(&face, "unload", &[])?;
        for known in &mut self.objects {
            let is_same = matches!(known, Some(Object::Instance(known)) if Rc::ptr_eq(known, own));
            if is_same {
                *known = None;
            }
        }
        Ok(())
    }

    /// Отвечает на действия пользователя, пока форма открыта. Без формы — пока
    /// открыта хотя бы одна.
    pub(super) fn serve(&mut self, form: Option<&Rc<dyn Foreign>>) -> Result<(), Break> {
        loop {
            self.drain()?;
            let is_open = match form {
                Some(own) => self.host.is_shown(own),
                None => self.host.has_forms(),
            };
            if !is_open {
                return Ok(());
            }
            let is_alive = self.paused(|host| host.attend(true));
            if !is_alive || self.stop.load(Ordering::Relaxed) {
                return Err(Break::Cancelled);
            }
            // Срок ограничивает зависший код, а не работу человека с формой.
            self.deadline = Instant::now() + self.limits.time;
            self.react()?;
        }
    }

    /// Отвечает на события принятого действия.
    fn react(&mut self) -> Result<(), Break> {
        while let Some(news) = self.host.acted()? {
            let done = self.answer(news).and_then(|()| self.drain());
            if let Err(reason) = done {
                self.host.dismiss();
                return Err(reason);
            }
        }
        Ok(())
    }

    /// `DoEvents`: действия в открытых формах, которые уже случились.
    pub(crate) fn breathe(&mut self) -> Result<(), Break> {
        while self.host.attend(false) {
            self.react()?;
            self.tick()?;
        }
        Ok(())
    }

    /// Форма, которой принадлежит окно.
    pub(super) fn form(&self, face: &Rc<dyn Foreign>) -> Option<Rc<Instance>> {
        let mut own = self.forms.iter().filter_map(std::rc::Weak::upgrade);
        own.find(|own| own.face.as_ref().is_some_and(|own| own.is_same(&**face)))
    }
}

/// `Load` ничего не показывает: форма появляется уже при вычислении аргумента.
pub(crate) fn load(_: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    match own {
        [Value::Object(Object::Instance(own))] if own.face.is_some() => Ok(Value::Empty),
        _ => Err(Fault::TYPE.into()),
    }
}

pub(crate) fn unload(machine: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    let [Value::Object(Object::Instance(own))] = own else {
        return Err(Fault::TYPE.into());
    };
    machine.unload(own, Closing::ByCode)?;
    Ok(Value::Empty)
}
