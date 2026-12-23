//! О чём говорят ведущий и участник.

use serde::{Deserialize, Serialize};

/// Имя участника длиннее обрезается.
pub const MAX_NAME: usize = 60;

/// Что разрешено участнику.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Right {
    Read,
    Edit,
}

/// Участник возвращается после обрыва связи.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    pub token: [u8; 16],
    /// Сколько общих записей уже в его документе. `None` — документ нужен
    /// заново.
    pub seen: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Версия программы. Правки понимает только такая же.
    pub program: String,
    pub name: String,
    pub resume: Option<Resume>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// Место участника. Из него он берёт номера для нового содержимого.
    pub lane: u32,
    pub token: [u8; 16],
    pub right: Right,
    /// Сколько общих записей уже есть у ведущего. Пока участник их не
    /// получил, он догоняет остальных.
    pub last: u64,
    /// Документ на начало работы. Вернувшемуся участнику он не нужен.
    pub start: Option<Vec<u8>>,
}

/// Один из участников. Ведущий — место 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Participant {
    pub lane: u32,
    pub name: String,
    /// На связи. Имена вышедших нужны журналу.
    pub is_here: bool,
}

/// Почему участник не вошёл или больше не участвует.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// У ведущего другая версия программы.
    Version(String),
    /// Ведущий не пустил.
    Declined,
    /// Свободных мест нет.
    Full,
    /// Ведущий отключил участника.
    Removed,
    /// Ведущий закончил совместную работу.
    Ended,
    /// Участника не было слишком долго: пропущенных правок уже нет.
    Forgotten,
    /// Правка участника не разобрана или противоречит документу.
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromGuest {
    Hello(Hello),
    /// Правка для общего порядка.
    Batch(Vec<u8>),
    /// Где участник работает и к какому числу общих записей это относится.
    /// `None` — место неизвестно.
    Cursor {
        base: u64,
        place: Option<Vec<u8>>,
    },
    Bye,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromHost {
    /// Ведущий решает, пустить ли участника.
    Waiting,
    Welcome(Welcome),
    /// Дальше соединения не будет.
    Refused(Refusal),
    /// Запись общего порядка.
    Record(Vec<u8>),
    Right(Right),
    /// Все участники сеанса.
    People(Vec<Participant>),
    /// Где работает участник с этим местом. Относится к документу со всеми
    /// записями, отправленными раньше.
    Cursor {
        lane: u32,
        place: Option<Vec<u8>>,
    },
}
