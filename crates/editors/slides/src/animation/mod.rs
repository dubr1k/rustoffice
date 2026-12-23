//! Анимация слайда: эффекты по порядку и то, из чего они состоят.
//!
//! Модель повторяет запись PowerPoint, поэтому показ воспроизводит и эффекты,
//! которых нет в галерее программы. Время — в миллисекундах.

mod lettering;
mod paths;
mod preset;
mod route;
mod space;
mod transition;

pub use lettering::{Gap, Lettering, TextUnit};
pub use preset::{Preset, presets, variant_code};
pub use route::{Leg, Route, Spot};
pub use space::Space;
pub use transition::{Direction, Timing, Transition, TransitionKind, TransitionOption};

use ro_shapes::Color;

use crate::ShapeId;

/// Действие длится, пока не сменится слайд.
pub const FOREVER: u32 = u32::MAX;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum EffectClass {
    #[default]
    Entrance,
    Emphasis,
    Exit,
    /// Движение по пути.
    Path,
    /// Запуск, пауза или остановка звука и видео.
    Media,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Start {
    #[default]
    Click,
    /// Вместе с предыдущим эффектом.
    With,
    /// После предыдущего эффекта.
    After,
}

/// К чему относится эффект внутри фигуры.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Part {
    #[default]
    Whole,
    /// Абзацы с первого по последний включительно.
    Paragraphs(u32, u32),
    /// Фигура без текста.
    Background,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Effect {
    /// Номер эффекта в файле. По нему запись находит исходный XML.
    pub origin: Option<u32>,
    pub shape: ShapeId,
    pub part: Part,
    pub class: EffectClass,
    /// Номер эффекта и его вариант в галерее PowerPoint.
    pub preset: u32,
    pub variant: u32,
    pub start: Start,
    /// Фигура, щелчок по которой запускает эффект вместо общего порядка.
    pub trigger: Option<ShapeId>,
    /// Номер сборки в файле. У нового эффекта его нет.
    pub group: Option<u32>,
    pub delay: u32,
    /// Текст идёт по словам или буквам, а не целиком.
    pub letters: Option<Lettering>,
    pub actions: Vec<Action>,
}

/// Одно изменение внутри эффекта.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Action {
    pub change: Change,
    /// Задержка от начала эффекта.
    pub begin: u32,
    pub duration: u32,
    /// Число повторов в тысячных долях.
    pub repeat: u32,
    /// После прямого хода действие идёт обратно.
    pub reverses: bool,
    /// Доли времени на разгон и торможение, в стотысячных.
    pub accelerate: u32,
    pub decelerate: u32,
    /// Состояние сохраняется после конца.
    pub holds: bool,
    /// Точки «время, положение» для неравномерного хода, в долях единицы.
    pub pace: Vec<(f64, f64)>,
}

impl Action {
    pub fn new(change: Change, begin: u32, duration: u32) -> Self {
        Self {
            change,
            begin,
            duration,
            repeat: 1000,
            reverses: false,
            accelerate: 0,
            decelerate: 0,
            holds: true,
            pace: Vec::new(),
        }
    }

    /// Время вместе с повторами. `None` — без конца.
    pub fn length(&self) -> Option<u32> {
        if self.duration == FOREVER || self.repeat == FOREVER {
            return None;
        }
        let once = u64::from(self.duration) * if self.reverses { 2 } else { 1 };
        let whole = once.saturating_mul(u64::from(self.repeat)) / 1000;
        Some(whole.min(u64::from(FOREVER - 1)) as u32)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Change {
    /// Мгновенно задаёт свойство: `style.visibility`, `fillcolor` и другие.
    Set { attribute: String, value: Value },
    /// Меняет число от ключа к ключу.
    Animate { attribute: String, keys: Vec<Key> },
    /// Маска появления или исчезновения: `fade`, `wipe(left)`.
    Filter { name: String, is_out: bool },
    /// Путь в долях слайда в записи VML.
    Move { path: String },
    /// Конечный размер относительно исходного, в стотысячных долях.
    Scale { from: (i32, i32), to: (i32, i32) },
    /// Поворот в шестидесятитысячных долях градуса.
    Turn { from: i64, to: i64 },
    /// Меняет цвет заливки, линии или текста.
    Tint { attribute: String, to: Color },
    /// Команда звуку или видео.
    Command { name: String },
}

/// Значение в миг `at` — в стотысячных долях длительности.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Key {
    pub at: u32,
    pub value: Value,
    /// Формула, в которой `$` — число ключа.
    pub formula: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Value {
    Number(f64),
    /// Слово или формула вроде `#ppt_x-.2`.
    Text(String),
    Flag(bool),
    Color(Color),
}

impl Effect {
    /// Время от начала эффекта до конца последнего действия. `None` — эффект
    /// идёт до смены слайда.
    pub fn length(&self) -> Option<u32> {
        let mut last = 0;
        for action in &self.actions {
            last = last.max(action.begin.saturating_add(action.length()?));
        }
        Some(last)
    }

    /// Длительность основной части без мгновенных действий.
    pub fn duration(&self) -> u32 {
        let own = self.actions.iter().filter(|action| action.duration > 1);
        let ends = own.map(|action| action.begin.saturating_add(action.duration));
        ends.max().unwrap_or(0)
    }

    /// Растягивает все действия под новую длительность.
    pub fn set_duration(&mut self, duration: u32) {
        let before = self.duration();
        if before == 0 || before == FOREVER || duration == 0 {
            return;
        }
        let scale = |value: u32| {
            let scaled = f64::from(value) * f64::from(duration) / f64::from(before);
            scaled.round() as u32
        };
        for action in &mut self.actions {
            let is_instant = action.duration <= 1;
            action.begin = scale(action.begin);
            if !is_instant {
                action.duration = scale(action.duration).max(1);
            } else if action.begin >= duration {
                // Фигура скрывается за миг до конца исчезновения.
                action.begin = duration.saturating_sub(1);
            }
        }
    }

    /// Показывает ли эффект скрытую до него фигуру.
    pub fn reveals(&self) -> bool {
        let shown = self.actions.iter().any(|action| {
            matches!(&action.change, Change::Set { attribute, value: Value::Text(value) }
                if attribute == "style.visibility" && value == "visible")
        });
        shown || self.class == EffectClass::Entrance
    }

    pub fn hides(&self) -> bool {
        self.class == EffectClass::Exit
    }

    /// Относится ли эффект к этому абзацу фигуры.
    pub fn covers(&self, paragraph: u32) -> bool {
        match self.part {
            Part::Whole => true,
            Part::Paragraphs(from, to) => (from..=to).contains(&paragraph),
            Part::Background => false,
        }
    }

    /// Путь, по которому эффект ведёт фигуру.
    pub fn route(&self) -> Option<Route> {
        self.actions.iter().find_map(|action| match &action.change {
            Change::Move { path } => Some(Route::parse(path)),
            _ => None,
        })
    }

    /// Меняет путь. Время и разгон сохраняются.
    pub fn set_route(&mut self, route: &Route) {
        for action in &mut self.actions {
            if let Change::Move { path } = &mut action.change {
                *path = route.text();
            }
        }
    }
}
