//! Хозяин макроса: сводит объектную модель, постоянные Office и окна.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ro_basic::value::{Foreign, Value};
use ro_basic::{Fault, Given, Host, InputBox, Locale, MessageBox, News, Paused, Reached};

use crate::constants;
use crate::desk::Desk;
use crate::form::{self, Forms};
use crate::given::{arranged, needed, text, whole};
use crate::suite::Suite;

pub(crate) struct Stage<'a> {
    pub suite: Box<dyn Suite>,
    pub forms: Forms,
    pub desk: &'a mut dyn Desk,
    pub locale: Locale,
    /// Сколько ждали ответа в `Application.InputBox`.
    pub waited: Duration,
}

impl Stage<'_> {
    /// `Application.InputBox`: тип ответа проверяется, отказ даёт `False`.
    fn ask(&mut self, own: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 8] = [
            "prompt",
            "title",
            "default",
            "left",
            "top",
            "helpfile",
            "helpcontextid",
            "type",
        ];
        let [prompt, title, value, _, _, _, _, kind] = arranged(own, NAMES)?;
        let kind = whole(&kind)?.unwrap_or(2);
        // Значением по умолчанию может быть диапазон: в поле встаёт его адрес.
        let value = match &value {
            Value::Object(ro_basic::value::Object::Foreign(own)) => {
                let address = self.suite.call(own, "address", &[])?;
                Some(address.to_text(self.locale)?.to_string())
            }
            other => text(other, self.locale)?,
        };
        let mut input = InputBox {
            text: needed(text(&prompt, self.locale)?)?,
            title: text(&title, self.locale)?,
            value: value.unwrap_or_default(),
        };
        loop {
            let start = Instant::now();
            let answer = self.desk.input(&input);
            self.waited += start.elapsed();
            let Some(answer) = answer else {
                return Ok(Value::Boolean(false));
            };
            if let Some(value) = self.answer(&answer, kind) {
                return Ok(value);
            }
            // Непонятный ответ спрашивается заново.
            input.value = answer;
        }
    }

    /// Отдаёт окну нынешний вид форм.
    fn refresh(&mut self) {
        if let Some(own) = self.forms.changes() {
            self.desk.show_forms(own);
        }
    }

    fn answer(&mut self, answer: &str, kind: i64) -> Option<Value> {
        let own = Value::text(answer);
        if kind & 8 != 0 {
            let found = self.suite.bracket(answer.trim_start_matches('='));
            if let Ok(value @ Value::Object(_)) = found {
                return Some(value);
            }
        }
        if kind & 1 != 0
            && let Ok(number) = own.number_in(self.locale)
        {
            return Some(Value::Double(number));
        }
        if kind & 4 != 0
            && let Ok(truth) = own.truth(self.locale)
        {
            return Some(Value::Boolean(truth));
        }
        (kind & 2 != 0 || kind == 0).then_some(own)
    }
}

impl Host for Stage<'_> {
    fn locale(&self) -> Locale {
        self.locale
    }

    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault> {
        if given.is_empty()
            && let Some(value) = constants::find(name)
        {
            return Ok(Some(Value::Long(value)));
        }
        self.suite.global(name, given)
    }

    fn module(&mut self, name: &str) -> Option<Value> {
        self.suite.module(name)
    }

    fn call(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        if form::is_own(object) {
            let own = self.forms.call(object, member, given, &mut *self.suite)?;
            // Пока код работает, форма показывает ход работы только по просьбе.
            if matches!(member, "repaint" | "show" | "hide" | "unload") {
                self.refresh();
            }
            return Ok(own);
        }
        if member == "inputbox" && object.class() == "Application" {
            self.refresh();
            return self.ask(given);
        }
        self.suite.call(object, member, given)
    }

    fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        value: Value,
    ) -> Result<(), Fault> {
        if form::is_own(object) {
            return self
                .forms
                .set(object, member, given, &value, &mut *self.suite);
        }
        self.suite.set(object, member, given, value)
    }

    fn items(&mut self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        if form::is_own(object) {
            return self.forms.items(object);
        }
        self.suite.items(object)
    }

    fn bracket(&mut self, text: &str) -> Result<Value, Fault> {
        self.suite.bracket(text)
    }

    fn create(&mut self, _: &str) -> Option<Value> {
        None
    }

    fn message(&mut self, message: &MessageBox) -> i32 {
        self.refresh();
        self.desk.message(message)
    }

    fn input(&mut self, input: &InputBox) -> Option<String> {
        self.refresh();
        self.desk.input(input)
    }

    fn form(&mut self, name: &str) -> Result<Option<Rc<dyn Foreign>>, Fault> {
        self.forms.create(name, &mut *self.suite)
    }

    fn has_member(&self, form: &Rc<dyn Foreign>, name: &str) -> bool {
        self.forms.has_member(form, name)
    }

    fn is_shown(&self, form: &Rc<dyn Foreign>) -> bool {
        self.forms.is_shown(form)
    }

    fn has_forms(&self) -> bool {
        self.forms.has_shown()
    }

    fn attend(&mut self, waits: bool) -> bool {
        if !self.forms.has_shown() {
            return false;
        }
        self.refresh();
        let deed = self.desk.attend(waits);
        let is_known = deed.is_some();
        if let Some(deed) = deed {
            self.forms.attend(deed);
        }
        is_known
    }

    fn acted(&mut self) -> Result<Option<News>, Fault> {
        self.forms.acted(&mut *self.suite)
    }

    fn dismiss(&mut self) {
        self.forms.dismiss();
    }

    fn news(&mut self) -> Option<News> {
        let own = self.forms.news();
        own.or_else(|| self.suite.news().map(News::Event))
    }

    fn print(&mut self, line: &str) {
        self.desk.print(line);
    }

    fn now(&mut self) -> f64 {
        self.desk.now()
    }

    fn waited(&self) -> Duration {
        self.waited
    }

    fn reached(&mut self, place: &Reached<'_>) -> bool {
        self.desk.reached(place)
    }

    fn catches(&self) -> bool {
        self.desk.catches()
    }

    fn pause(&mut self, view: &Paused) {
        self.desk.pause(view);
    }
}
