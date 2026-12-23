//! Стили: у каждого свои свойства, остальные берутся у предка.

use std::rc::Rc;

use crate::file::{File, Message};

/// Цепочка предков длиннее бывает только у повреждённого файла.
const MAX_DEPTH: usize = 32;

/// Один стиль из цепочки.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    pub id: u64,
    pub message: Message<'a>,
    /// Имя, предок и признак безымянной правки.
    pub about: Message<'a>,
}

impl Step<'_> {
    /// Есть ли у стиля имя, которое видит человек.
    pub fn name(&self) -> Option<String> {
        let is_variation = self.about.flag(4).unwrap_or(false);
        self.about
            .text(1)
            .filter(|name| !is_variation && !name.trim().is_empty())
    }
}

/// Стиль и его предки, от своего к самому общему.
#[derive(Debug, Clone, Default)]
pub struct Style<'a>(Rc<[Step<'a>]>);

impl<'a> Style<'a> {
    /// `about` — путь до общего описания стиля внутри сообщения.
    pub fn read(file: &'a File, id: Option<u64>, kind: u32, about: &[u64]) -> Self {
        let mut steps: Vec<Step> = Vec::new();
        let mut next = id;
        while let Some(id) = next {
            if steps.len() == MAX_DEPTH || steps.iter().any(|own| own.id == id) {
                break;
            }
            let Some(message) = file.get(Some(id), &[kind]) else {
                break;
            };
            let about = message.path(about).unwrap_or_default();
            next = about.reference(3);
            steps.push(Step { id, message, about });
        }
        Self(steps.into())
    }

    pub fn steps(&self) -> &[Step<'a>] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Ближайшее значение из свойств, которые лежат в поле `group`.
    pub fn find<T>(&self, group: u64, get: impl Fn(Message<'a>) -> Option<T>) -> Option<T> {
        self.0
            .iter()
            .filter_map(|own| own.message.message(group))
            .find_map(get)
    }
}

/// Свойство, которое стиль может явно отключить: `Some(None)` — отключено.
pub fn switched<'a, T>(
    own: Message<'a>,
    off: u64,
    get: impl Fn(Message<'a>) -> Option<T>,
) -> Option<Option<T>> {
    match own.flag(off) {
        Some(true) => Some(None),
        _ => get(own).map(Some),
    }
}
