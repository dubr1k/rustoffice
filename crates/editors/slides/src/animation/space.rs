//! Переходы, в которых слайды двигаются в пространстве.

use ro_i18n::Phrase;

use super::Direction;
use super::transition::SIDES;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Space {
    /// Слайды на соседних гранях куба, зритель снаружи.
    Cube(Direction),
    /// Слайды на соседних стенах, зритель внутри.
    Room(Direction),
    /// Как куб, но поворачивается только содержимое.
    Rotate(Direction),
    /// Как комната, но поворачивается только содержимое.
    Orbit(Direction),
    /// Прежний слайд открывается двумя створками.
    Doors {
        is_vertical: bool,
    },
    /// Новый слайд закрывается двумя створками.
    Window {
        is_vertical: bool,
    },
    Gallery(Direction),
    Conveyor(Direction),
    Ferris(Direction),
    /// Слайды меняются местами.
    Switch(Direction),
    /// Новый слайд на обороте прежнего.
    Flip(Direction),
    /// Содержимое сдвигается, фон остаётся.
    Pan(Direction),
    FlyThrough {
        is_out: bool,
        has_bounce: bool,
    },
    Warp {
        is_out: bool,
    },
    Reveal {
        side: Direction,
        through_black: bool,
    },
    Flash,
}

type SpaceOption = (String, Phrase, Space);

impl Space {
    /// Имя для запросов и название. Вариант на них не влияет.
    pub fn title(self) -> (&'static str, Phrase) {
        match self {
            Self::Cube(_) => ("cube", Phrase::new("Куб", "Cube")),
            Self::Room(_) => ("room", Phrase::new("Комната", "Room")),
            Self::Rotate(_) => ("rotate", Phrase::new("Вращение", "Rotate")),
            Self::Orbit(_) => ("orbit", Phrase::new("Орбита", "Orbit")),
            Self::Doors { .. } => ("doors", Phrase::new("Двери", "Doors")),
            Self::Window { .. } => ("window", Phrase::new("Окно", "Window")),
            Self::Gallery(_) => ("gallery", Phrase::new("Галерея", "Gallery")),
            Self::Conveyor(_) => ("conveyor", Phrase::new("Конвейер", "Conveyor")),
            Self::Ferris(_) => (
                "ferris_wheel",
                Phrase::new("Колесо обозрения", "Ferris wheel"),
            ),
            Self::Switch(_) => ("switch", Phrase::new("Обмен местами", "Switch")),
            Self::Flip(_) => ("flip", Phrase::new("Переворот", "Flip")),
            Self::Pan(_) => ("pan", Phrase::new("Панорама", "Pan")),
            Self::FlyThrough { .. } => ("fly_through", Phrase::new("Пролёт", "Fly through")),
            Self::Warp { .. } => ("warp", Phrase::new("Приближение", "Warp")),
            Self::Reveal { .. } => ("reveal", Phrase::new("Проявление", "Reveal")),
            Self::Flash => ("flash", Phrase::new("Вспышка", "Flash")),
        }
    }

    pub fn options(self) -> Vec<SpaceOption> {
        match self {
            Self::Cube(_) => sides(4, Self::Cube),
            Self::Room(_) => sides(4, Self::Room),
            Self::Rotate(_) => sides(4, Self::Rotate),
            Self::Orbit(_) => sides(4, Self::Orbit),
            Self::Pan(_) => sides(4, Self::Pan),
            Self::Gallery(_) => sides(2, Self::Gallery),
            Self::Conveyor(_) => sides(2, Self::Conveyor),
            Self::Ferris(_) => sides(2, Self::Ferris),
            Self::Switch(_) => sides(2, Self::Switch),
            Self::Flip(_) => sides(2, Self::Flip),
            Self::Doors { .. } => leaves(|is_vertical| Self::Doors { is_vertical }),
            Self::Window { .. } => leaves(|is_vertical| Self::Window { is_vertical }),
            Self::FlyThrough { .. } => {
                let names = [
                    ("in", "Вперёд", "In"),
                    ("out", "Назад", "Out"),
                    ("in_bounce", "Вперёд с отскоком", "In with bounce"),
                    ("out_bounce", "Назад с отскоком", "Out with bounce"),
                ];
                named(names, |at| Self::FlyThrough {
                    is_out: at % 2 == 1,
                    has_bounce: at >= 2,
                })
            }
            Self::Warp { .. } => named(
                [("in", "Вперёд", "In"), ("out", "Назад", "Out")],
                |at| Self::Warp { is_out: at == 1 },
            ),
            Self::Reveal { .. } => {
                let names = [
                    ("left", "Влево", "Left"),
                    ("right", "Вправо", "Right"),
                    (
                        "left_through_black",
                        "Влево через чёрный",
                        "Left through black",
                    ),
                    (
                        "right_through_black",
                        "Вправо через чёрный",
                        "Right through black",
                    ),
                ];
                named(names, |at| Self::Reveal {
                    side: match at % 2 {
                        0 => Direction::Left,
                        _ => Direction::Right,
                    },
                    through_black: at >= 2,
                })
            }
            Self::Flash => Vec::new(),
        }
    }
}

/// Первые две стороны — влево и вправо.
fn sides(count: usize, make: fn(Direction) -> Space) -> Vec<SpaceOption> {
    let known = SIDES.iter().take(count);
    known
        .map(|(side, code, name)| ((*code).to_owned(), *name, make(*side)))
        .collect()
}

fn leaves(make: fn(bool) -> Space) -> Vec<SpaceOption> {
    let names = [
        ("vertical", "По вертикали", "Vertical"),
        ("horizontal", "По горизонтали", "Horizontal"),
    ];
    named(names, |at| make(at == 0))
}

fn named<const N: usize>(
    names: [(&str, &'static str, &'static str); N],
    make: impl Fn(usize) -> Space,
) -> Vec<SpaceOption> {
    let known = names.into_iter().enumerate();
    known
        .map(|(at, (code, russian, english))| {
            (code.to_owned(), Phrase::new(russian, english), make(at))
        })
        .collect()
}
