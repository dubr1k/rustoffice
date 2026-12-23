//! Исполнение макроса.
//!
//! Машина работает в собственном потоке с большим стеком (см. [`isolated`]) и
//! останавливается сама: по времени, памяти, глубине вызовов или отмене. Код
//! макроса такую остановку перехватить не может.

mod assign;
mod call;
mod evaluate;
mod events;
mod forms;
mod frame;
mod names;
mod objects;
mod place;
mod report;
mod step;
mod watch;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) use call::Passed;
pub(crate) use forms::{load, unload};
use frame::Frame;
pub use report::{Break, Failure};

use crate::Locale;
use crate::fault::Fault;
use crate::host::Host;
use crate::program::{Access, Code, Program, SourceKind};
use crate::syntax::Name;
use crate::value::{Instance, Kind, Object, Order, Rules, Slot, Value, meter, slot};

/// Стек потока. Память под него система выделяет по мере надобности.
const STACK: usize = 256 * 1024 * 1024;
/// Вложенность вызовов и выражений вместе. На один уровень приходится больше
/// 12 КБ стека, этого хватает и сборке без оптимизации.
const MAX_DEPTH: usize = 20_000;
/// Как часто смотреть на часы.
const CHECK_EVERY: u32 = 256;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Время работы без учёта открытых окон макроса.
    pub time: Duration,
    /// Байты, занятые значениями.
    pub memory: usize,
    /// Вызовы процедур друг из друга.
    pub calls: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(60),
            memory: 512 * 1024 * 1024,
            calls: 2000,
        }
    }
}

/// Запускает работу в отдельном потоке с нужным стеком и ждёт её.
pub fn isolated<T: Send>(work: impl FnOnce() -> T + Send) -> std::io::Result<Option<T>> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("macro".to_owned())
            .stack_size(STACK)
            .spawn_scoped(scope, work)?;
        Ok(thread.join().ok())
    })
}

pub struct Machine<'a> {
    pub(crate) program: Rc<Program>,
    pub(crate) host: &'a mut dyn Host,
    pub(crate) locale: Locale,
    limits: Limits,
    deadline: Instant,
    stop: Arc<AtomicBool>,
    ticks: u32,
    depth: usize,
    frames: Vec<Frame>,
    /// Переменные модулей и уже посчитанные постоянные.
    shared: Vec<HashMap<Name, Slot>>,
    /// Объекты документа, к которым относятся модули, и формы, доступные по
    /// имени.
    objects: Vec<Option<Object>>,
    /// Все живые формы.
    forms: Vec<std::rc::Weak<Instance>>,
    /// Кто слушает события объектов хозяина.
    watchers: Vec<events::Watcher>,
    /// Насколько глубоко ответы на события вложены друг в друга.
    reactions: usize,
    /// Переменные `Static`: модуль, процедура, имя.
    statics: HashMap<(usize, Name, Name), Slot>,
    /// Постоянные, которые сейчас считаются: защита от круга.
    pending: Vec<(usize, Name)>,
    pub(crate) error: Fault,
    /// Где возникла ошибка, пока её никто не перехватил.
    origin: Option<crate::host::Location>,
    pub(crate) random: u32,
}

impl<'a> Machine<'a> {
    pub fn new(
        program: Rc<Program>,
        host: &'a mut dyn Host,
        limits: Limits,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, Box<Failure>> {
        let count = program.units.len();
        let mut machine = Self {
            locale: host.locale(),
            program,
            host,
            limits,
            deadline: Instant::now() + limits.time,
            stop,
            ticks: 0,
            depth: 0,
            frames: Vec::new(),
            shared: vec![HashMap::new(); count],
            objects: vec![None; count],
            forms: Vec::new(),
            watchers: Vec::new(),
            reactions: 0,
            statics: HashMap::new(),
            pending: Vec::new(),
            error: Self::NO_ERROR,
            origin: None,
            // Начальное состояние генератора Office: числа повторяются, пока
            // код не вызовет Randomize.
            random: 0x50000,
        };
        let prepared = machine.prepare();
        prepared.map_err(|reason| machine.failure(reason))?;
        Ok(machine)
    }

    const NO_ERROR: Fault = Fault {
        number: 0,
        text: crate::fault::Message::Own(String::new()),
        source: None,
    };

    /// Создаёт переменные модулей.
    fn prepare(&mut self) -> Result<(), Break> {
        let program = Rc::clone(&self.program);
        for (at, unit) in program.units.iter().enumerate() {
            self.objects[at] = match unit.kind {
                SourceKind::Object => match self.host.module(&unit.name) {
                    Some(Value::Object(own)) => Some(own),
                    _ => None,
                },
                _ => None,
            };
            // У класса и формы переменные свои в каждом экземпляре.
            if matches!(unit.kind, SourceKind::Standard | SourceKind::Object) {
                self.shared[at] = self.fields(at)?;
            }
        }
        Ok(())
    }

    /// Вызывает процедуру по имени модуля и процедуры.
    pub fn call(
        &mut self,
        module: &str,
        procedure: &str,
        given: Vec<Value>,
    ) -> Result<Value, Box<Failure>> {
        let found = self.program.find(&module.to_lowercase()).and_then(|at| {
            let unit = &self.program.units[at];
            let code = unit.procedure(&procedure.to_lowercase(), Access::Call);
            // У формы, кроме своих процедур, есть методы окна: `Show`.
            let is_face = code.is_none() && unit.kind == SourceKind::Form;
            (is_face || code.is_some()).then(|| (at, code.cloned()))
        });
        let Some((at, code)) = found else {
            let fault = Fault::UNKNOWN.about(format!("{module}.{procedure}"));
            return Err(self.failure(fault.into()));
        };
        let given = given.into_iter().map(Passed::value).collect();
        self.entry(|own| match (own.object(at)?, code) {
            (me, Some(code)) => own.invoke(&code, me, given),
            (Some(me), None) => own.member(&me, &procedure.to_lowercase().into(), given),
            (None, None) => Err(Fault::OBJECT.into()),
        })
    }

    /// Сообщает коду о событии. Возвращает аргументы такими, какими их оставили
    /// обработчики: через них отказываются от действия.
    pub fn fire(&mut self, event: &crate::Event) -> Result<Vec<Value>, Box<Failure>> {
        self.entry(|own| own.signal(event))
    }

    /// Работа, которую начинает хозяин. Она закончена, когда закрыты все формы.
    fn entry<T: Default>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, Break>,
    ) -> Result<T, Box<Failure>> {
        self.deadline = Instant::now() + self.limits.time;
        self.origin = None;
        self.reactions = 0;
        let result = work(self).and_then(|value| {
            self.farewell()?;
            self.serve(None)?;
            Ok(value)
        });
        self.frames.clear();
        self.depth = 0;
        match result {
            // `End` прекращает работу и сбрасывает переменные.
            Err(Break::End) => {
                self.statics.clear();
                let prepared = self.prepare();
                prepared.map_err(|reason| self.failure(reason))?;
                Ok(T::default())
            }
            result => result.map_err(|reason| self.failure(reason)),
        }
    }

    fn failure(&mut self, reason: Break) -> Box<Failure> {
        Box::new(Failure {
            reason,
            location: self.origin.take(),
        })
    }

    /// Проверка пределов на каждом шаге.
    pub(crate) fn tick(&mut self) -> Result<(), Break> {
        // Счётчик памяти дешёвый, а удвоение строки в цикле заняло бы всю
        // память за три десятка шагов. Часы дороже, на них смотрим реже.
        self.check_memory(0)?;
        self.ticks = self.ticks.wrapping_add(1);
        if !self.ticks.is_multiple_of(CHECK_EVERY) {
            return Ok(());
        }
        if self.stop.load(Ordering::Relaxed) {
            return Err(Break::Cancelled);
        }
        if Instant::now() > self.deadline + self.host.waited() {
            return Err(Break::Time);
        }
        Ok(())
    }

    /// Хватит ли места ещё на `size` байт.
    pub(crate) fn check_memory(&self, size: usize) -> Result<(), Break> {
        match meter::used().saturating_add(size) > self.limits.memory {
            true => Err(Break::Memory),
            false => Ok(()),
        }
    }

    /// Показывает окно. Пока пользователь думает, время макроса не идёт.
    pub(crate) fn paused<T>(&mut self, show: impl FnOnce(&mut dyn Host) -> T) -> T {
        let start = Instant::now();
        let output = show(self.host);
        self.deadline += start.elapsed();
        output
    }

    fn nested<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T, Break>) -> Result<T, Break> {
        if self.depth >= MAX_DEPTH {
            return Err(Fault::STACK.into());
        }
        self.depth += 1;
        let output = work(self);
        self.depth -= 1;
        output
    }

    pub(crate) fn rules(&self) -> Rules {
        let unit = self
            .frames
            .last()
            .map(|own| &self.program.units[own.code.module]);
        Rules {
            locale: self.locale,
            order: match unit.is_some_and(|own| own.compares_text) {
                true => Order::Text,
                false => Order::Binary,
            },
        }
    }

    fn top(&mut self) -> &mut Frame {
        // Кадр есть всегда, пока что-то вычисляется: его кладёт `invoke`.
        self.frames.last_mut().expect("нет кадра вызова")
    }

    fn module(&self) -> usize {
        self.frames.last().map_or(0, |own| own.code.module)
    }

    /// Выполняет работу от имени модуля, а не текущей процедуры.
    fn within<T>(
        &mut self,
        module: usize,
        work: impl FnOnce(&mut Self) -> Result<T, Break>,
    ) -> Result<T, Break> {
        let blank: Rc<Code> = Rc::clone(&self.program.units[module].blank);
        self.frames.push(Frame::new(blank, None, HashMap::new()));
        let output = self.nested(work);
        self.frames.pop();
        output
    }

    /// Прощается с объектами, у которых есть `Class_Terminate`.
    fn farewell(&mut self) -> Result<(), Break> {
        for own in crate::value::farewells() {
            let unit = &self.program.units[own.module];
            let name = match unit.kind {
                SourceKind::Form => "userform_terminate",
                _ => "class_terminate",
            };
            let Some(code) = unit.procedure(name, Access::Call) else {
                continue;
            };
            let code = Rc::clone(code);
            let instance = crate::value::Instance::new(own.class, own.module, own.fields, own.face);
            let me = Object::Instance(Rc::new(instance));
            self.invoke(&code, Some(me), Vec::new())?;
        }
        Ok(())
    }

    /// Новая переменная с начальным значением.
    fn fresh(&mut self, kind: Kind) -> Result<Slot, Break> {
        let blank = self.blank(&kind)?;
        Ok(slot(kind, blank))
    }
}
