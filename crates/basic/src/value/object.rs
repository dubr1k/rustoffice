//! Объекты: классы проекта, коллекции и объекты программы-хозяина.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use super::collection::{Collection, Dictionary};
use super::meter::{Charge, discard};
use super::{Kind, Value};
use crate::syntax::Name;
use crate::value::Pattern;

/// Переменная. Передача по ссылке делит её между процедурами.
#[derive(Debug)]
pub struct Variable {
    pub(crate) kind: Kind,
    pub(crate) value: RefCell<Value>,
}

pub(crate) type Slot = Rc<Variable>;

pub(crate) fn slot(kind: Kind, value: Value) -> Slot {
    Rc::new(Variable {
        kind,
        value: RefCell::new(value),
    })
}

/// Объект документа или окна. Язык знает о нём только имя класса, члены
/// разбирает хозяин.
pub trait Foreign: Any + fmt::Debug {
    fn class(&self) -> &str;

    /// Один ли это объект для `Is`.
    fn is_same(&self, other: &dyn Foreign) -> bool;
}

#[derive(Debug, Clone)]
pub enum Object {
    Nothing,
    Instance(Rc<Instance>),
    Collection(Rc<RefCell<Collection>>),
    Dictionary(Rc<RefCell<Dictionary>>),
    /// Регулярное выражение и то, что оно нашло.
    Pattern(Rc<Pattern>),
    Foreign(Rc<dyn Foreign>),
    /// Объект `Err`.
    Error,
}

impl Object {
    pub(crate) fn class(&self) -> &str {
        match self {
            Self::Nothing => "Nothing",
            Self::Instance(own) => &own.class,
            Self::Collection(_) => "Collection",
            Self::Dictionary(_) => "Dictionary",
            Self::Pattern(own) => own.class(),
            Self::Foreign(own) => own.class(),
            Self::Error => "ErrObject",
        }
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nothing, Self::Nothing) | (Self::Error, Self::Error) => true,
            (Self::Instance(one), Self::Instance(two)) => Rc::ptr_eq(one, two),
            (Self::Collection(one), Self::Collection(two)) => Rc::ptr_eq(one, two),
            (Self::Dictionary(one), Self::Dictionary(two)) => Rc::ptr_eq(one, two),
            (Self::Pattern(one), Self::Pattern(two)) => Rc::ptr_eq(one, two),
            (Self::Foreign(one), Self::Foreign(two)) => one.is_same(&**two),
            _ => false,
        }
    }

    /// Число, которое отличает живые объекты друг от друга.
    pub(crate) fn identity(&self) -> usize {
        match self {
            Self::Nothing | Self::Error => 0,
            Self::Instance(own) => Rc::as_ptr(own).addr(),
            Self::Collection(own) => Rc::as_ptr(own).addr(),
            Self::Dictionary(own) => Rc::as_ptr(own).addr(),
            Self::Pattern(own) => Rc::as_ptr(own).addr(),
            Self::Foreign(own) => Rc::as_ptr(own).cast::<()>().addr(),
        }
    }
}

/// Экземпляр класса проекта.
#[derive(Debug)]
pub struct Instance {
    pub(crate) class: Rc<str>,
    /// Номер модуля класса в программе.
    pub(crate) module: usize,
    pub(crate) fields: RefCell<HashMap<Name, Slot>>,
    /// Объекты, которые слушают события этого, и имя переменной у каждого.
    pub(crate) listeners: RefCell<Vec<(std::rc::Weak<Instance>, Name)>>,
    /// Окно формы.
    pub(crate) face: Option<Rc<dyn Foreign>>,
    /// У класса есть `Class_Terminate`.
    pub(crate) has_end: Cell<bool>,
    _charge: Charge,
}

/// Поля экземпляра, который уже никому не нужен, но должен проститься.
pub(crate) struct Farewell {
    pub(crate) class: Rc<str>,
    pub(crate) module: usize,
    pub(crate) fields: HashMap<Name, Slot>,
    pub(crate) face: Option<Rc<dyn Foreign>>,
}

thread_local! {
    static FAREWELLS: RefCell<Vec<Farewell>> = const { RefCell::new(Vec::new()) };
}

/// Экземпляры, для которых пора вызвать `Class_Terminate`.
pub(crate) fn farewells() -> Vec<Farewell> {
    FAREWELLS.with(|own| std::mem::take(&mut *own.borrow_mut()))
}

impl Instance {
    pub(crate) fn new(
        class: Rc<str>,
        module: usize,
        fields: HashMap<Name, Slot>,
        face: Option<Rc<dyn Foreign>>,
    ) -> Self {
        let _charge = Charge::new(256 + fields.len() * 96);
        Self {
            class,
            module,
            fields: RefCell::new(fields),
            listeners: RefCell::default(),
            face,
            has_end: Cell::new(false),
            _charge,
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let fields = std::mem::take(self.fields.get_mut());
        if self.has_end.get() {
            let farewell = Farewell {
                class: Rc::clone(&self.class),
                module: self.module,
                fields,
                face: self.face.take(),
            };
            let _ = FAREWELLS.try_with(|own| own.borrow_mut().push(farewell));
            return;
        }
        // Поле, взятое по ссылке, ещё живёт в другом месте.
        let own = fields.into_values().filter_map(Rc::into_inner);
        discard(own.map(|slot| slot.value.into_inner()));
    }
}

/// Значение собственного типа `Type`.
#[derive(Debug)]
pub struct Record {
    pub(crate) name: Name,
    pub(crate) fields: Vec<(Name, Kind, Value)>,
    _charge: Charge,
}

impl Clone for Record {
    fn clone(&self) -> Self {
        Self::new(self.name.clone(), self.fields.clone())
    }
}

impl Record {
    pub(crate) fn new(name: Name, fields: Vec<(Name, Kind, Value)>) -> Self {
        let _charge = Charge::new(64 + fields.len() * size_of::<(Name, Kind, Value)>());
        Self {
            name,
            fields,
            _charge,
        }
    }

    pub(crate) fn field(&self, name: &str) -> Option<&Value> {
        let mut own = self.fields.iter();
        own.find(|(own, ..)| &**own == name).map(|own| &own.2)
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        discard(self.fields.drain(..).map(|own| own.2));
    }
}
