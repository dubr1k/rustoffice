//! Шаги процедуры.

use std::cmp::Ordering;
use std::rc::Rc;

use super::frame::Hidden;
use super::place::Spot;
use super::{Break, Machine};
use crate::fault::Fault;
use crate::host::Location;
use crate::program::{Back, Op, Trap};
use crate::syntax::{Binary, Expr, Printed, Resize, Statement, Test, Variable};
use crate::value::{self, Array, Kind, Slot, Text, Value, slot};

/// Ширина столбца `Debug.Print` с запятой.
const COLUMN: usize = 14;

impl Machine<'_> {
    /// Выполняет верхний кадр до выхода из него.
    pub(super) fn run(&mut self) -> Result<(), Break> {
        loop {
            let frame = self.top();
            let code = Rc::clone(&frame.code);
            let at = frame.at;
            let Some(step) = code.steps.get(at) else {
                return Ok(());
            };
            frame.at += 1;
            // Возврат на ту же строку — новый проход цикла.
            let is_new = step.line != 0 && (step.line != frame.line || at <= frame.seen);
            frame.seen = at;
            if is_new {
                frame.line = step.line;
            }
            self.tick()?;
            if is_new {
                self.reach(step)?;
            }
            let done = self.step(&step.op).and_then(|goes_on| {
                self.farewell()?;
                self.drain()?;
                Ok(goes_on)
            });
            match done {
                Ok(true) => {}
                Ok(false) => {
                    // Выход из обработчика ошибок очищает Err.
                    if self.top().failed.is_some() {
                        self.error = Self::NO_ERROR;
                    }
                    return Ok(());
                }
                Err(reason) => self.caught(at, step.line, reason)?,
            }
        }
    }

    /// Передаёт ошибку обработчику этой процедуры или вызвавшей.
    fn caught(&mut self, at: usize, line: usize, reason: Break) -> Result<(), Break> {
        if self.origin.is_none() {
            if let Break::Fault(fault) = &reason
                && self.host.catches()
                && !self.is_handled()
            {
                self.halt(Some(fault.clone()))?;
            }
            let frame = self.top();
            let procedure = frame.code.title.to_string();
            let module = frame.code.module;
            self.origin = Some(Location {
                module: self.program.units[module].title.to_string(),
                procedure,
                line,
            });
        }
        let Break::Fault(fault) = reason else {
            return Err(reason);
        };
        let frame = self.top();
        let trap = match frame.failed {
            // Ошибка внутри обработчика уходит выше.
            Some(_) => Trap::Off,
            None => frame.trap,
        };
        match trap {
            Trap::Off | Trap::Forget => return Err(Break::Fault(fault)),
            // Следующий шаг уже выбран.
            Trap::Next => {}
            Trap::At(to) => {
                frame.failed = Some(at);
                frame.at = to;
            }
        }
        self.error = fault;
        self.origin = None;
        Ok(())
    }

    /// Выполняет шаг. `false` — процедура закончена.
    fn step(&mut self, op: &Op) -> Result<bool, Break> {
        match op {
            Op::Run(own) => self.statement(own)?,
            Op::Jump(to) => self.top().at = *to,
            Op::Unless(condition, to) => {
                if !self.condition(condition)? {
                    self.top().at = *to;
                }
            }
            Op::When(condition, to) => {
                if self.condition(condition)? {
                    self.top().at = *to;
                }
            }
            Op::With(place, object) => {
                let spot = self.spot(object)?;
                // Место записи остаётся местом, объект берётся один раз.
                let spot = match self.read(&spot)? {
                    Value::Record(_) => spot,
                    own @ Value::Object(_) => Spot::Value(own),
                    _ => return Err(Fault::OBJECT.into()),
                };
                self.top().places[*place] = Hidden::With(spot);
            }
            Op::Choose(place, own) => {
                let value = self.scalar(own)?;
                self.top().places[*place] = Hidden::Value(value);
            }
            Op::Case(place, tests, other) => {
                let Hidden::Value(value) = &self.top().places[*place] else {
                    return Err(Fault::LOOP.into());
                };
                let value = value.clone();
                let mut is_found = false;
                for test in tests {
                    if self.test(&value, test)? {
                        is_found = true;
                        break;
                    }
                }
                if !is_found {
                    self.top().at = *other;
                }
            }
            Op::For {
                place,
                variable,
                from,
                to,
                step,
                exit,
            } => {
                let from = self.scalar(from)?;
                let to = self.scalar(to)?;
                let step = match step {
                    Some(own) => self.scalar(own)?,
                    None => Value::Integer(1),
                };
                self.assign(variable, from, false)?;
                let is_over = self.is_over(variable, &to, &step)?;
                self.top().places[*place] = Hidden::Range(to, step);
                if is_over {
                    self.top().at = *exit;
                }
            }
            Op::Next {
                place,
                variable,
                body,
            } => {
                let Hidden::Range(to, step) = &self.top().places[*place] else {
                    return Err(Fault::LOOP.into());
                };
                let (to, step) = (to.clone(), step.clone());
                let own = self.scalar(variable)?;
                let next = value::binary(Binary::Add, &own, &step, self.rules())?;
                self.assign(variable, next, false)?;
                if !self.is_over(variable, &to, &step)? {
                    self.top().at = *body;
                }
            }
            Op::Each { place, source } => {
                let items = self.items(source)?;
                self.top().places[*place] = Hidden::Items(items.into_iter());
            }
            Op::Take {
                place,
                variable,
                exit,
            } => {
                let Hidden::Items(items) = &mut self.top().places[*place] else {
                    return Err(Fault::LOOP.into());
                };
                match items.next() {
                    Some(value) => {
                        let is_set = matches!(value, Value::Object(_));
                        self.assign(variable, value, is_set)?;
                    }
                    None => self.top().at = *exit,
                }
            }
            Op::GoSub(to) => {
                let limit = self.limits.calls;
                let frame = self.top();
                if frame.returns.len() >= limit {
                    return Err(Fault::STACK.into());
                }
                frame.returns.push(frame.at);
                frame.at = *to;
            }
            Op::Return => {
                let frame = self.top();
                frame.at = frame.returns.pop().ok_or(Fault::RETURN)?;
            }
            Op::OnGo(own, places, returns) => {
                let at = self.scalar(own)?.long(self.locale)?;
                if !(0..=255).contains(&at) {
                    return Err(Fault::ARGUMENT.into());
                }
                let at = usize::try_from(at - 1).ok();
                if let Some(to) = at.and_then(|at| places.get(at)) {
                    let frame = self.top();
                    if *returns {
                        frame.returns.push(frame.at);
                    }
                    frame.at = *to;
                }
            }
            Op::OnError(trap) => {
                self.error = Self::NO_ERROR;
                let frame = self.top();
                match trap {
                    Trap::Forget => frame.failed = None,
                    trap => frame.trap = *trap,
                }
            }
            Op::Resume(back) => {
                let frame = self.top();
                let failed = frame.failed.take().ok_or(Fault::RESUME)?;
                frame.at = match back {
                    None => failed,
                    Some(Back::Next) => failed + 1,
                    Some(Back::At(to)) => *to,
                };
                self.error = Self::NO_ERROR;
            }
            Op::Leave => return Ok(false),
            Op::End => return Err(Break::End),
        }
        Ok(true)
    }

    fn condition(&mut self, own: &Expr) -> Result<bool, Break> {
        match self.scalar(own)? {
            // Неизвестное считается ложью.
            Value::Null => Ok(false),
            value => Ok(value.truth(self.locale)?),
        }
    }

    fn test(&mut self, value: &Value, test: &Test) -> Result<bool, Break> {
        let mut holds = |kind, own: &Expr| {
            let own = self.scalar(own)?;
            let result = value::binary(kind, value, &own, self.rules())?;
            Ok::<_, Break>(matches!(result, Value::Boolean(true)))
        };
        match test {
            Test::Equal(own) => holds(Binary::Equal, own),
            Test::Is(kind, own) => holds(*kind, own),
            Test::Between(first, last) => {
                Ok(holds(Binary::GreaterEqual, first)? && holds(Binary::LessEqual, last)?)
            }
        }
    }

    /// Прошёл ли счётчик конец цикла.
    fn is_over(&mut self, variable: &Expr, to: &Value, step: &Value) -> Result<bool, Break> {
        let value = self.scalar(variable)?;
        let locale = self.locale;
        let order = value.number_in(locale)?.partial_cmp(&to.number_in(locale)?);
        Ok(match step.number_in(locale)? < 0.0 {
            true => order == Some(Ordering::Less),
            false => order == Some(Ordering::Greater),
        })
    }

    fn statement(&mut self, own: &Statement) -> Result<(), Break> {
        match own {
            Statement::Let(target, value) => {
                let value = self.scalar(value)?;
                self.assign(target, value, false)?;
            }
            Statement::Set(target, value) => {
                let value = self.evaluate(value)?;
                self.assign(target, value, true)?;
            }
            Statement::Call(own) => {
                let spot = self.spot(own)?;
                // Одинокое имя переменной — ошибка автора, а не вызов.
                if matches!(spot, Spot::Slot(_) | Spot::Path(..)) {
                    return Err(Fault::UNKNOWN.into());
                }
            }
            Statement::Dim(own) => {
                let is_static = self.top().code.is_static;
                own.iter()
                    .try_for_each(|own| self.declare(own, is_static))?;
            }
            Statement::Static(own) => {
                own.iter().try_for_each(|own| self.declare(own, true))?;
            }
            Statement::Const(own) => {
                for own in own {
                    let value = self.scalar(&own.value)?;
                    let kind = self.kind(own.kind.as_ref(), None)?;
                    let value = value.coerce(&kind, self.locale)?;
                    let own_slot = slot(Kind::Variant, value);
                    self.top().locals.insert(own.name.clone(), own_slot);
                }
            }
            Statement::ReDim(own) => own.iter().try_for_each(|own| self.resize(own))?,
            Statement::Erase(own) => {
                for target in own {
                    self.erase(target)?;
                }
            }
            Statement::Mid(target, from, size, value) => {
                self.replace_part(target, from, size.as_ref(), value)?;
            }
            Statement::Align(target, value, is_right) => {
                let spot = self.spot(target)?;
                let (old, new) = (self.read(&spot)?, self.scalar(value)?);
                let (old, new) = (old.to_text(self.locale)?, new.to_text(self.locale)?);
                let (width, size) = (old.size(), new.size());
                let text: String = new.chars().take(width).collect();
                let gap = " ".repeat(width.saturating_sub(size));
                let text = if *is_right { gap + &text } else { text + &gap };
                self.write(&spot, Value::text(text))?;
            }
            Statement::Print(own) => self.print(own)?,
            Statement::Raise(own) => {
                let number = self.scalar(own)?.long(self.locale)?;
                return Err(Fault::of(number).into());
            }
            Statement::Event(name, arguments) => self.raise(name, arguments)?,
            Statement::Blocked(word) => return Err(Break::Blocked(word.to_string())),
            Statement::Assert(own) => {
                if !self.condition(own)? {
                    self.halt(None)?;
                }
            }
            // На `Stop` останавливает отладчик, до самого шага.
            Statement::Stop => {}
            // Остальное сборка превращает в отдельные шаги.
            _ => {}
        }
        Ok(())
    }

    /// Переменная процедуры. Повторный проход через `Dim` её не очищает.
    fn declare(&mut self, own: &Variable, is_static: bool) -> Result<(), Break> {
        if self.top().locals.contains_key(&own.name) {
            return Ok(());
        }
        let slot: Slot = if is_static {
            let frame = self.top();
            let key = (frame.code.module, frame.code.name.clone(), own.name.clone());
            match self.statics.get(&key) {
                Some(slot) => Rc::clone(slot),
                None => {
                    let slot = self.declared(own)?;
                    self.statics.insert(key, Rc::clone(&slot));
                    slot
                }
            }
        } else {
            self.declared(own)?
        };
        self.top().locals.insert(own.name.clone(), slot);
        Ok(())
    }

    fn resize(&mut self, own: &Resize) -> Result<(), Break> {
        let bounds = self.bounds(&own.bounds)?;
        let count = bounds.iter().fold(1_usize, |count, (first, last)| {
            let size = i64::from(*last) - i64::from(*first) + 1;
            count.saturating_mul(usize::try_from(size).unwrap_or(0))
        });
        self.check_memory(count.saturating_mul(size_of::<Value>()))?;
        let spot = self.spot(&own.target)?;
        let old = match self.read(&spot)? {
            Value::Array(own) => Some(own),
            Value::Empty => None,
            _ => return Err(Fault::TYPE.into()),
        };
        if old.as_ref().is_some_and(|own| !own.is_dynamic) {
            return Err(Fault::LOCKED.into());
        }
        let kind = match (&own.kind, &old) {
            (Some(_), _) => self.kind(own.kind.as_ref(), None)?,
            (None, Some(own)) => own.kind.clone(),
            (None, None) => Kind::Variant,
        };
        drop(old);
        let blank = self.blank(&kind)?;
        let keeps = own.keeps;
        self.change(&spot, |value, _| {
            if keeps
                && let Value::Array(own) = value
                && !own.bounds().is_empty()
            {
                return Rc::make_mut(own).resize(bounds, &blank);
            }
            *value = Value::Array(Rc::new(Array::new(kind, bounds, &blank)?));
            Ok(())
        })
    }

    fn erase(&mut self, target: &Expr) -> Result<(), Break> {
        let spot = self.spot(target)?;
        let kind = match self.read(&spot)? {
            Value::Array(own) => own.kind.clone(),
            _ => return Err(Fault::TYPE.into()),
        };
        let blank = self.blank(&kind)?;
        self.change(&spot, |value, _| {
            if let Value::Array(own) = value {
                Rc::make_mut(own).erase(&blank);
            }
            Ok(())
        })
    }

    /// `Mid(текст, 2, 3) = "…"`: длина строки не меняется.
    fn replace_part(
        &mut self,
        target: &Expr,
        from: &Expr,
        size: Option<&Expr>,
        value: &Expr,
    ) -> Result<(), Break> {
        let locale = self.locale;
        let spot = self.spot(target)?;
        let text: Text = self.read(&spot)?.to_text(locale)?;
        let from = usize::try_from(self.scalar(from)?.long(locale)?).unwrap_or(0);
        let size = match size {
            Some(own) => {
                let size = self.scalar(own)?.long(locale)?;
                usize::try_from(size).map_err(|_| Fault::ARGUMENT)?
            }
            None => usize::MAX,
        };
        let new = self.scalar(value)?.to_text(locale)?;
        let mut letters: Vec<char> = text.chars().collect();
        if from == 0 || from > letters.len() {
            return Err(Fault::ARGUMENT.into());
        }
        let places = letters[from - 1..].iter_mut().take(size);
        places
            .zip(new.chars())
            .for_each(|(place, letter)| *place = letter);
        self.write(&spot, Value::text(letters.into_iter().collect::<String>()))
    }

    fn print(&mut self, own: &[Printed]) -> Result<(), Break> {
        let mut line = String::new();
        for part in own {
            match part {
                Printed::Tab => {
                    let width = line.chars().count();
                    let next = (width / COLUMN + 1) * COLUMN;
                    line.extend(std::iter::repeat_n(' ', next - width));
                }
                Printed::Nothing => {}
                Printed::Value(own) => {
                    let value = self.scalar(own)?;
                    let text = match &value {
                        Value::Null => "Null".to_owned(),
                        value => value.to_text(self.locale)?.to_string(),
                    };
                    // У числа есть место под знак и пробел после.
                    let is_number = matches!(
                        value,
                        Value::Byte(_)
                            | Value::Integer(_)
                            | Value::Long(_)
                            | Value::Huge(_)
                            | Value::Single(_)
                            | Value::Double(_)
                            | Value::Currency(_)
                    );
                    if is_number && !text.starts_with('-') {
                        line.push(' ');
                    }
                    line.push_str(&text);
                    if is_number {
                        line.push(' ');
                    }
                }
            }
        }
        self.host.print(&line);
        Ok(())
    }
}
