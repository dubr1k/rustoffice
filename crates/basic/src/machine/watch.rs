//! Остановка на строке и снимок переменных для отладчика.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use super::frame::Frame;
use super::{Break, Machine};
use crate::Locale;
use crate::fault::Fault;
use crate::host::Location;
use crate::pause::{Call, Paused, Reached, Watched};
use crate::program::{Op, Step, Trap};
use crate::syntax::{Name, Statement};
use crate::value::{Kind, Object, Slot, Value};

/// Вызовы, у которых показаны переменные.
const MAX_CALLS: usize = 20;
/// Элементы одного массива, коллекции или объекта.
const MAX_PARTS: usize = 200;
/// Вложенность частей.
const MAX_DEPTH: usize = 4;
/// Значения одного снимка вместе с частями.
const MAX_VALUES: usize = 5_000;
const MAX_TEXT: usize = 300;

impl Machine<'_> {
    /// Начинается новая строка кода: отладчик может на ней остановиться.
    pub(super) fn reach(&mut self, step: &Step) -> Result<(), Break> {
        let place = Reached {
            module: &self.program.units[self.module()].title,
            line: step.line,
            depth: self.frames.len(),
            is_stop: matches!(step.op, Op::Run(Statement::Stop)),
        };
        match self.host.reached(&place) {
            true => self.halt(None),
            false => Ok(()),
        }
    }

    /// Показывает отладчику состояние и ждёт его.
    pub(super) fn halt(&mut self, fault: Option<Fault>) -> Result<(), Break> {
        let view = self.view(fault);
        self.paused(|host| host.pause(&view));
        match self.stop.load(Ordering::Relaxed) {
            true => Err(Break::Cancelled),
            false => Ok(()),
        }
    }

    /// Перехватит ли ошибку верхнего кадра какая-нибудь процедура.
    pub(super) fn is_handled(&self) -> bool {
        self.frames
            .iter()
            .any(|own| own.failed.is_none() && matches!(own.trap, Trap::At(_) | Trap::Next))
    }

    fn view(&self, fault: Option<Fault>) -> Paused {
        let mut watcher = Watcher {
            left: MAX_VALUES,
            locale: self.locale,
        };
        let frames = self.frames.iter().rev();
        // Кадр без имени считает постоянные модуля, в коде его нет.
        let frames = frames.filter(|own| !own.code.title.is_empty());
        let calls = frames.enumerate().map(|(number, own)| {
            let unit = &self.program.units[own.code.module];
            let is_near = number < MAX_CALLS;
            Call {
                place: Location {
                    module: unit.title.to_string(),
                    procedure: own.code.title.to_string(),
                    line: own.line,
                },
                variables: match is_near {
                    true => watcher.frame(own),
                    false => Vec::new(),
                },
                shared: match is_near {
                    true => watcher.fields(&self.shared[own.code.module], 0),
                    false => Vec::new(),
                },
            }
        });
        Paused {
            calls: calls.collect(),
            fault,
        }
    }
}

struct Watcher {
    left: usize,
    locale: Locale,
}

impl Watcher {
    fn frame(&mut self, frame: &Frame) -> Vec<Watched> {
        let mut output = self.fields(&frame.locals, 0);
        if let Some(Object::Instance(own)) = &frame.me {
            let me = Value::Object(Object::Instance(std::rc::Rc::clone(own)));
            output.insert(0, self.value("me".to_owned(), None, &me, 0));
        }
        output
    }

    /// Переменные по алфавиту: порядок объявления язык не хранит.
    fn fields(&mut self, own: &HashMap<Name, Slot>, depth: usize) -> Vec<Watched> {
        let mut names: Vec<_> = own.iter().collect();
        names.sort_unstable_by(|one, other| one.0.cmp(other.0));
        let own = names.into_iter().take(MAX_PARTS).map(|(name, slot)| {
            // Значение, которое сейчас меняется, заняться не даст.
            match slot.value.try_borrow() {
                Ok(value) => self.value(name.to_string(), Some(&slot.kind), &value, depth),
                Err(_) => Watched {
                    name: name.to_string(),
                    ..Watched::default()
                },
            }
        });
        own.collect()
    }

    fn value(
        &mut self,
        name: String,
        declared: Option<&Kind>,
        value: &Value,
        depth: usize,
    ) -> Watched {
        self.left = self.left.saturating_sub(1);
        let own = value.type_name();
        let kind = match declared {
            Some(Kind::Variant) if !matches!(value, Value::Empty) => format!("Variant/{own}"),
            Some(Kind::Variant) => "Variant".to_owned(),
            _ => own,
        };
        let goes_on = depth < MAX_DEPTH && self.left > 0;
        Watched {
            name,
            kind,
            value: self.text(value),
            parts: match goes_on {
                true => self.parts(value, depth + 1),
                false => Vec::new(),
            },
        }
    }

    fn text(&self, value: &Value) -> String {
        match value {
            Value::Text(own) => {
                let text = own.to_string();
                let mut letters = text.chars();
                let short: String = letters.by_ref().take(MAX_TEXT).collect();
                let rest = if letters.next().is_some() { "…" } else { "" };
                format!("\"{short}{rest}\"")
            }
            Value::Array(own) => {
                let bounds = own.bounds().iter();
                let bounds = bounds.map(|(first, last)| format!("{first} To {last}"));
                format!("({})", bounds.collect::<Vec<_>>().join(", "))
            }
            Value::Object(Object::Collection(own)) => match own.try_borrow() {
                Ok(own) => format!("Count = {}", own.len()),
                Err(_) => String::new(),
            },
            Value::Object(Object::Dictionary(own)) => match own.try_borrow() {
                Ok(own) => format!("Count = {}", own.len()),
                Err(_) => String::new(),
            },
            Value::Object(Object::Nothing) => "Nothing".to_owned(),
            Value::Object(_) | Value::Record(_) => String::new(),
            Value::Empty => "Empty".to_owned(),
            Value::Null => "Null".to_owned(),
            Value::Missing => "Missing".to_owned(),
            Value::Error(number) => format!("Error {number}"),
            other => {
                let text = other.to_text(self.locale);
                text.map(|own| own.to_string()).unwrap_or_default()
            }
        }
    }

    fn parts(&mut self, value: &Value, depth: usize) -> Vec<Watched> {
        match value {
            Value::Array(own) => {
                let bounds = own.bounds().to_vec();
                let items = own.items().iter().take(MAX_PARTS).enumerate();
                let items = items.map(|(at, item)| {
                    let name = address(&bounds, at);
                    self.value(name, None, item, depth)
                });
                items.collect()
            }
            Value::Record(own) => {
                let fields = own.fields.iter().take(MAX_PARTS);
                let fields = fields.map(|(name, kind, value)| {
                    self.value(name.to_string(), Some(kind), value, depth)
                });
                fields.collect()
            }
            Value::Object(Object::Instance(own)) => match own.fields.try_borrow() {
                Ok(fields) => self.fields(&fields, depth),
                Err(_) => Vec::new(),
            },
            Value::Object(Object::Collection(own)) => {
                let Ok(own) = own.try_borrow() else {
                    return Vec::new();
                };
                let items = own.values().take(MAX_PARTS).enumerate();
                let items =
                    items.map(|(at, item)| self.value(format!("({})", at + 1), None, item, depth));
                items.collect()
            }
            Value::Object(Object::Dictionary(own)) => {
                let Ok(own) = own.try_borrow() else {
                    return Vec::new();
                };
                let items = own.keys().into_iter().zip(own.values()).take(MAX_PARTS);
                let items = items.map(|(key, item)| {
                    let name = format!("({})", self.text(&key));
                    self.value(name, None, &item, depth)
                });
                items.collect()
            }
            _ => Vec::new(),
        }
    }
}

/// Адрес элемента по его номеру. Первое измерение меняется быстрее.
fn address(bounds: &[(i32, i32)], mut at: usize) -> String {
    let places = bounds.iter().map(|(first, last)| {
        let size = usize::try_from(i64::from(*last) - i64::from(*first) + 1).unwrap_or(1);
        let size = size.max(1);
        let own = i64::from(*first) + (at % size) as i64;
        at /= size;
        own.to_string()
    });
    format!("({})", places.collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn items_are_named_by_their_place() {
        assert_eq!(address(&[(1, 5)], 2), "(3)");
        assert_eq!(address(&[(0, 1), (1, 3)], 3), "(1, 2)");
    }
}
