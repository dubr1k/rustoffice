//! Граница с программой-хозяином: документ, окно и часы.
//!
//! Язык сам ничего вокруг себя не видит. Всё, что доступно макросу, хозяин
//! отдаёт через этот контракт, поэтому файлов, сети и программ в нём нет.

use std::rc::Rc;
use std::time::Duration;

use crate::Locale;
use crate::event::News;
use crate::fault::Fault;
use crate::pause::{Paused, Reached};
use crate::syntax::Name;
use crate::value::{Foreign, Value};

/// Аргумент обращения к объекту.
#[derive(Debug, Clone)]
pub struct Given {
    /// Имя строчными буквами: `After:=x`.
    pub name: Option<Name>,
    pub value: Value,
}

/// Окно `MsgBox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBox {
    pub text: String,
    pub title: Option<String>,
    /// Кнопки и значок числом `vbYesNo + vbQuestion`.
    pub style: i32,
}

/// Окно `InputBox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputBox {
    pub text: String,
    pub title: Option<String>,
    pub value: String,
}

/// Место в исходном коде.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub module: String,
    pub procedure: String,
    /// Строка модуля с единицы.
    pub line: usize,
}

pub trait Host {
    fn locale(&self) -> Locale;

    /// Имя без объекта: `ActiveSheet`, `Range("A1")`, `xlUp`. `None` — такого
    /// имени нет.
    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault>;

    /// Объект документа, к которому относится модуль: лист, книга, документ.
    fn module(&mut self, name: &str) -> Option<Value>;

    /// Свойство или метод. Пустое имя — свойство по умолчанию. Неизвестный
    /// член — [`Fault::MEMBER`].
    fn call(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault>;

    fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        value: Value,
    ) -> Result<(), Fault>;

    /// Элементы для `For Each`.
    fn items(&mut self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault>;

    /// Запись в квадратных скобках: `[A1:B2]`.
    fn bracket(&mut self, text: &str) -> Result<Value, Fault>;

    /// Новый объект по имени класса, если хозяин такой знает.
    fn create(&mut self, class: &str) -> Option<Value>;

    /// Показывает сообщение и возвращает номер нажатой кнопки.
    fn message(&mut self, message: &MessageBox) -> i32;

    /// `None` — пользователь отказался.
    fn input(&mut self, input: &InputBox) -> Option<String>;

    /// Строка `Debug.Print`.
    fn print(&mut self, line: &str);

    /// Местное время числом дат VBA.
    fn now(&mut self) -> f64;

    /// Сколько времени заняли окна, которые хозяин открыл сам. В срок работы
    /// макроса оно не входит.
    fn waited(&self) -> Duration {
        Duration::ZERO
    }

    /// Новое окно формы по имени её модуля.
    fn form(&mut self, _: &str) -> Result<Option<Rc<dyn Foreign>>, Fault> {
        Ok(None)
    }

    /// Есть ли у окна такой элемент или свойство: в коде формы их пишут без
    /// `Me`.
    fn has_member(&self, _: &Rc<dyn Foreign>, _: &str) -> bool {
        false
    }

    fn is_shown(&self, _: &Rc<dyn Foreign>) -> bool {
        false
    }

    /// Открыта ли хоть одна форма.
    fn has_forms(&self) -> bool {
        false
    }

    /// Принимает действие пользователя в формах. `waits` — ждать его. `false` —
    /// ничего не случилось, а при ожидании — работу остановили.
    fn attend(&mut self, _: bool) -> bool {
        false
    }

    /// Следующее событие принятого действия. `None` — действие закончено.
    fn acted(&mut self) -> Result<Option<News>, Fault> {
        Ok(None)
    }

    /// Обработчик закончился ошибкой: остальные события действия не нужны.
    fn dismiss(&mut self) {}

    /// Следующее событие, которое вызвал сам код. Вызывается после каждого шага.
    fn news(&mut self) -> Option<News> {
        None
    }

    /// Начинается строка. `true` — остановиться на ней. Вызывается на каждой
    /// строке, поэтому ответ должен быть быстрым.
    fn reached(&mut self, _: &Reached<'_>) -> bool {
        false
    }

    /// Показать ли состояние при ошибке, которую код не перехватывает.
    fn catches(&self) -> bool {
        false
    }

    /// Макрос остановлен. Он продолжит работу, когда вызов вернётся.
    fn pause(&mut self, _: &Paused) {}
}
