//! Совместная правка: общий порядок записей и перенос своих правок через чужие.
//!
//! Порядок задаёт ведущий. Участник видит свои правки сразу, а когда приходит
//! чужая запись, откатывает неподтверждённые, применяет её и возвращает свои,
//! перенеся их на новые места. Последнее слово за ведущим, поэтому все копии
//! сходятся, даже если перенос у кого-то вышел иначе.

mod carry;
mod lane;
mod merged;
mod places;
mod recovery;
mod session;
mod sight;
mod splice;
mod trail;

use std::fmt;

use ro_i18n::Phrase;

pub use carry::{Carried, Concurrent, Loss, Order, Step};
pub use lane::Lane;
pub use merged::{merged, merged_value};
pub use places::Places;
pub use session::Received;
pub use sight::Held;
pub use splice::splice;

pub(crate) use session::Joint;
pub(crate) use sight::Sight;

/// Одно действие человека. Применяется целиком или не применяется совсем.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Action<O> {
    pub label: Phrase,
    pub steps: Vec<Step<O>>,
}

/// Правка участника, которую он отправляет ведущему.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Batch<O> {
    /// Порядковый номер у этого участника. По нему узнаётся повтор.
    pub number: u64,
    /// Сколько общих записей участник уже видел.
    pub base: u64,
    /// Без связи действий набирается много. Ведущий сводит их по одному:
    /// если одно не подошло, остальные остаются.
    pub actions: Vec<Action<O>>,
}

/// Запись общего порядка.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Record<O> {
    /// Номер в общем порядке, с единицы.
    pub place: u64,
    pub author: Lane,
    /// Номер правки у автора.
    pub number: u64,
    pub label: Phrase,
    /// Пустой список — правку применить не удалось, а место за ней осталось.
    pub steps: Vec<Step<O>>,
}

/// Адрес одного принятого шага, который заменил чужую правку.
/// Его назначает ведущий при применении. По сети адрес не передаётся.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Replacement {
    scope: crate::DocumentId,
    place: u64,
    step: usize,
    count: usize,
}

impl Replacement {
    /// Номер записи у ведущего, начиная с единицы.
    pub fn place(self) -> u64 {
        self.place
    }

    /// Индекс первого фрагмента внутри уже применённой записи, начиная с нуля.
    pub fn step(self) -> usize {
        self.step
    }
}

/// Правка, которая не сошлась с чужой.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clash {
    pub loss: Loss,
    /// Что делал автор.
    pub label: Phrase,
    /// Участник и шаг без однозначной обратной операции адреса не получают.
    pub replacement: Option<Replacement>,
    /// Чья правка не применилась или заменила чужую.
    pub author: Lane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointError {
    /// Документ не участвует в совместной работе.
    Alone,
    /// Записи пришли не по порядку: часть потерялась.
    Gap,
    /// Участник ссылается на записи, которых ведущий не помнит.
    Forgotten,
    /// Копия разошлась с общей, её нужно получить заново.
    Diverged,
    /// Программа сбилась на чужой правке, документ нужно восстановить.
    Crashed,
}

impl fmt::Display for JointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Alone => "документ не участвует в совместной работе",
            Self::Gap => "часть общих записей потерялась",
            Self::Forgotten => "ведущий не помнит этих записей",
            Self::Diverged => "копия разошлась с общей",
            Self::Crashed => "чужая правка сбила программу",
        })
    }
}

impl std::error::Error for JointError {}
