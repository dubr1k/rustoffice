//! Строка с учётом занятой памяти.

use std::fmt;
use std::ops::Deref;
use std::rc::Rc;

use super::meter::Charge;

/// Копия дешёвая: сам текст общий.
#[derive(Clone)]
pub struct Text(Rc<Body>);

struct Body {
    text: Box<str>,
    _charge: Charge,
}

impl Text {
    /// Длина в знаках.
    pub fn size(&self) -> usize {
        match self.is_ascii() {
            true => self.len(),
            false => self.chars().count(),
        }
    }
}

impl<T: Into<Box<str>>> From<T> for Text {
    fn from(text: T) -> Self {
        let text = text.into();
        let _charge = Charge::new(text.len() + 48);
        Self(Rc::new(Body { text, _charge }))
    }
}

impl Deref for Text {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0.text
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, formatter)
    }
}
