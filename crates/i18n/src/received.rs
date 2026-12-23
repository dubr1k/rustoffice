//! Фразы, которые пришли от другого участника совместной работы.
//!
//! Обычные фразы зашиты в программу и живут всё время её работы. Полученные
//! запоминаются по одному разу. Их число и длина ограничены, иначе собеседник
//! мог бы занять всю память.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Phrase;

const MAX_PHRASES: usize = 4096;
const MAX_LENGTH: usize = 600;

/// Вместо фразы, для которой места уже нет.
const OTHER: Phrase = Phrase::new("Правка участника", "Participant's edit");

static KNOWN: Mutex<Option<HashSet<Phrase>>> = Mutex::new(None);

impl Serialize for Phrase {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (self.russian, self.english).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Phrase {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (russian, english) = <(String, String)>::deserialize(deserializer)?;
        Ok(keep(&russian, &english))
    }
}

fn keep(russian: &str, english: &str) -> Phrase {
    if russian.len().max(english.len()) > MAX_LENGTH {
        return OTHER;
    }
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_default();
    let same = known
        .iter()
        .find(|own| own.russian == russian && own.english == english);
    if let Some(same) = same {
        return *same;
    }
    if known.len() >= MAX_PHRASES {
        return OTHER;
    }
    let keep = |text: &str| -> &'static str { Box::leak(text.to_owned().into_boxed_str()) };
    let phrase = Phrase::new(keep(russian), keep(english));
    known.insert(phrase);
    phrase
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_is_kept_once() {
        let first = keep("Набор текста", "Typing");
        let second = keep("Набор текста", "Typing");
        assert!(std::ptr::eq(first.russian, second.russian));
        assert_eq!(keep(&"а".repeat(MAX_LENGTH), ""), OTHER);
    }
}
