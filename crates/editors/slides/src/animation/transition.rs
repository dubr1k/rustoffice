//! Переход к слайду.

use ro_i18n::Phrase;

use super::Space;
use crate::SlideId;

/// Куда движется новый слайд или откуда он открывается.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Direction {
    #[default]
    Left,
    Up,
    Right,
    Down,
    LeftUp,
    RightUp,
    LeftDown,
    RightDown,
}

impl Direction {
    const NAMES: [(Direction, &'static str); 8] = [
        (Self::Left, "l"),
        (Self::Up, "u"),
        (Self::Right, "r"),
        (Self::Down, "d"),
        (Self::LeftUp, "lu"),
        (Self::RightUp, "ru"),
        (Self::LeftDown, "ld"),
        (Self::RightDown, "rd"),
    ];

    pub fn parse(name: &str) -> Option<Self> {
        let mut all = Self::NAMES.iter();
        all.find(|(_, known)| *known == name).map(|(side, _)| *side)
    }

    pub fn name(self) -> &'static str {
        let mut all = Self::NAMES.iter();
        all.find(|(side, _)| *side == self)
            .map_or("l", |(_, name)| name)
    }

    /// Сдвиг в долях слайда, куда уходит прежний слайд.
    pub fn shift(self) -> (f64, f64) {
        match self {
            Self::Left => (-1.0, 0.0),
            Self::Up => (0.0, -1.0),
            Self::Right => (1.0, 0.0),
            Self::Down => (0.0, 1.0),
            Self::LeftUp => (-1.0, -1.0),
            Self::RightUp => (1.0, -1.0),
            Self::LeftDown => (-1.0, 1.0),
            Self::RightDown => (1.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum TransitionKind {
    /// Мгновенная смена, при желании через чёрный.
    Cut {
        through_black: bool,
    },
    Fade {
        through_black: bool,
    },
    Push(Direction),
    Wipe(Direction),
    /// Новый слайд наезжает на прежний.
    Cover(Direction),
    /// Прежний слайд уезжает и открывает новый.
    Pull(Direction),
    Split {
        is_horizontal: bool,
        is_out: bool,
    },
    Blinds {
        is_vertical: bool,
    },
    Checker {
        is_vertical: bool,
    },
    Comb {
        is_vertical: bool,
    },
    RandomBar {
        is_vertical: bool,
    },
    Strips(Direction),
    Circle,
    Diamond,
    Plus,
    Wedge,
    Wheel {
        spokes: u32,
    },
    Zoom {
        is_out: bool,
    },
    Dissolve,
    Newsflash,
    /// Каждый раз другой переход.
    Random,
    /// Перемещение одинаковых фигур на новые места.
    Morph,
    /// Движение слайдов в пространстве.
    Space(Space),
    /// Незнакомый переход: сохраняется в файле, показывается растворением.
    Other,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Transition {
    /// `None` — слайд сменяется сразу, но время показа может быть задано.
    pub kind: Option<TransitionKind>,
    /// Длительность в миллисекундах.
    pub duration: u32,
    /// Сменять ли слайд по щелчку.
    pub on_click: bool,
    /// Через сколько миллисекунд сменить слайд без щелчка.
    pub after: Option<u32>,
    /// Записанное начало каждого шага анимации, который обычно ждёт щелчка:
    /// миллисекунды от появления слайда. Действует вместе с `after`.
    pub steps: Vec<u32>,
}

/// Время слайда, измеренное на репетиции. Переход в него не входит.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timing {
    pub slide: SlideId,
    pub time: u32,
    /// Начало каждого шага анимации.
    pub steps: Vec<u32>,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            kind: None,
            duration: 700,
            on_click: true,
            after: None,
            steps: Vec::new(),
        }
    }
}

pub(super) const SIDES: [(Direction, &str, Phrase); 4] = [
    (Direction::Left, "left", Phrase::new("Влево", "Left")),
    (Direction::Right, "right", Phrase::new("Вправо", "Right")),
    (Direction::Up, "up", Phrase::new("Вверх", "Up")),
    (Direction::Down, "down", Phrase::new("Вниз", "Down")),
];
const CORNERS: [(Direction, &str, Phrase); 4] = [
    (
        Direction::LeftUp,
        "left_up",
        Phrase::new("Влево и вверх", "Left and up"),
    ),
    (
        Direction::RightUp,
        "right_up",
        Phrase::new("Вправо и вверх", "Right and up"),
    ),
    (
        Direction::LeftDown,
        "left_down",
        Phrase::new("Влево и вниз", "Left and down"),
    ),
    (
        Direction::RightDown,
        "right_down",
        Phrase::new("Вправо и вниз", "Right and down"),
    ),
];

/// Вариант перехода: имя для запросов, название и сам переход.
pub type TransitionOption = (String, Phrase, TransitionKind);

impl TransitionKind {
    /// Переходы галереи в порядке показа.
    pub const ALL: [Self; 38] = [
        Self::Fade {
            through_black: false,
        },
        Self::Push(Direction::Left),
        Self::Wipe(Direction::Left),
        Self::Split {
            is_horizontal: false,
            is_out: true,
        },
        Self::Cover(Direction::Left),
        Self::Pull(Direction::Left),
        Self::Morph,
        Self::Circle,
        Self::Diamond,
        Self::Plus,
        Self::Zoom { is_out: true },
        Self::Wedge,
        Self::Wheel { spokes: 1 },
        Self::Blinds { is_vertical: false },
        Self::Checker { is_vertical: false },
        Self::Comb { is_vertical: false },
        Self::RandomBar { is_vertical: false },
        Self::Strips(Direction::LeftUp),
        Self::Dissolve,
        Self::Newsflash,
        Self::Cut {
            through_black: false,
        },
        Self::Space(Space::Cube(Direction::Left)),
        Self::Space(Space::Room(Direction::Left)),
        Self::Space(Space::Rotate(Direction::Left)),
        Self::Space(Space::Orbit(Direction::Left)),
        Self::Space(Space::Doors { is_vertical: true }),
        Self::Space(Space::Window { is_vertical: true }),
        Self::Space(Space::Gallery(Direction::Left)),
        Self::Space(Space::Conveyor(Direction::Left)),
        Self::Space(Space::Ferris(Direction::Left)),
        Self::Space(Space::Switch(Direction::Left)),
        Self::Space(Space::Flip(Direction::Left)),
        Self::Space(Space::Pan(Direction::Left)),
        Self::Space(Space::FlyThrough {
            is_out: false,
            has_bounce: false,
        }),
        Self::Space(Space::Warp { is_out: false }),
        Self::Space(Space::Reveal {
            side: Direction::Left,
            through_black: false,
        }),
        Self::Space(Space::Flash),
        Self::Random,
    ];

    /// Имя для запросов и название. Вариант на них не влияет.
    pub fn title(self) -> (&'static str, Phrase) {
        match self {
            Self::Cut { .. } => ("cut", Phrase::new("Сразу", "Cut")),
            Self::Fade { .. } => ("fade", Phrase::new("Растворение", "Fade")),
            Self::Push(_) => ("push", Phrase::new("Сдвиг", "Push")),
            Self::Wipe(_) => ("wipe", Phrase::new("Шторка", "Wipe")),
            Self::Cover(_) => ("cover", Phrase::new("Наезд", "Cover")),
            Self::Pull(_) => ("uncover", Phrase::new("Открытие", "Uncover")),
            Self::Split { .. } => ("split", Phrase::new("Разделение", "Split")),
            Self::Blinds { .. } => ("blinds", Phrase::new("Жалюзи", "Blinds")),
            Self::Checker { .. } => ("checker", Phrase::new("Клетки", "Checkerboard")),
            Self::Comb { .. } => ("comb", Phrase::new("Гребень", "Comb")),
            Self::RandomBar { .. } => (
                "random_bars",
                Phrase::new("Случайные полосы", "Random bars"),
            ),
            Self::Strips(_) => ("strips", Phrase::new("Лестница", "Strips")),
            Self::Circle => ("circle", Phrase::new("Круг", "Circle")),
            Self::Diamond => ("diamond", Phrase::new("Ромб", "Diamond")),
            Self::Plus => ("plus", Phrase::new("Крест", "Plus")),
            Self::Wedge => ("wedge", Phrase::new("Клин", "Wedge")),
            Self::Wheel { .. } => ("wheel", Phrase::new("Колесо", "Wheel")),
            Self::Zoom { .. } => ("box", Phrase::new("Рамка", "Box")),
            Self::Dissolve => ("dissolve", Phrase::new("Рассыпание", "Dissolve")),
            Self::Newsflash => ("newsflash", Phrase::new("Увеличение", "Newsflash")),
            Self::Random => ("random", Phrase::new("Случайный", "Random")),
            Self::Morph => ("morph", Phrase::new("Превращение", "Morph")),
            Self::Space(own) => own.title(),
            Self::Other => ("other", Phrase::new("Особый", "Special")),
        }
    }

    /// Варианты перехода. Пустой список — настраивать нечего.
    pub fn options(self) -> Vec<TransitionOption> {
        let sides = |make: fn(Direction) -> Self, with_corners: bool| {
            let corners = CORNERS.iter().filter(move |_| with_corners);
            let all = SIDES.iter().chain(corners);
            all.map(|(side, code, name)| ((*code).to_owned(), *name, make(*side)))
                .collect::<Vec<_>>()
        };
        let pair = |a: (&str, Phrase, Self), b: (&str, Phrase, Self)| {
            [a, b]
                .map(|(code, name, kind)| (code.to_owned(), name, kind))
                .to_vec()
        };
        let lines = |make: fn(bool) -> Self| {
            pair(
                (
                    "horizontal",
                    Phrase::new("По горизонтали", "Horizontal"),
                    make(false),
                ),
                (
                    "vertical",
                    Phrase::new("По вертикали", "Vertical"),
                    make(true),
                ),
            )
        };
        let black = |make: fn(bool) -> Self| {
            pair(
                ("smooth", Phrase::new("Обычно", "Smooth"), make(false)),
                (
                    "through_black",
                    Phrase::new("Через чёрный", "Through black"),
                    make(true),
                ),
            )
        };
        match self {
            Self::Cut { .. } => black(|through_black| Self::Cut { through_black }),
            Self::Fade { .. } => black(|through_black| Self::Fade { through_black }),
            Self::Push(_) => sides(Self::Push, false),
            Self::Wipe(_) => sides(Self::Wipe, false),
            Self::Cover(_) => sides(Self::Cover, true),
            Self::Pull(_) => sides(Self::Pull, true),
            Self::Strips(_) => {
                let corners = CORNERS.iter();
                corners
                    .map(|(side, code, name)| ((*code).to_owned(), *name, Self::Strips(*side)))
                    .collect()
            }
            Self::Split { .. } => {
                let names = [
                    ("vertical_out", "По вертикали наружу", "Vertical out"),
                    ("vertical_in", "По вертикали внутрь", "Vertical in"),
                    ("horizontal_out", "По горизонтали наружу", "Horizontal out"),
                    ("horizontal_in", "По горизонтали внутрь", "Horizontal in"),
                ];
                let split = |(at, (code, russian, english)): (usize, (&str, _, _))| {
                    let kind = Self::Split {
                        is_horizontal: at >= 2,
                        is_out: at % 2 == 0,
                    };
                    (code.to_owned(), Phrase::new(russian, english), kind)
                };
                names.into_iter().enumerate().map(split).collect()
            }
            Self::Blinds { .. } => lines(|is_vertical| Self::Blinds { is_vertical }),
            Self::Checker { .. } => lines(|is_vertical| Self::Checker { is_vertical }),
            Self::Comb { .. } => lines(|is_vertical| Self::Comb { is_vertical }),
            Self::RandomBar { .. } => lines(|is_vertical| Self::RandomBar { is_vertical }),
            Self::Zoom { .. } => pair(
                (
                    "out",
                    Phrase::new("Наружу", "Out"),
                    Self::Zoom { is_out: true },
                ),
                (
                    "in",
                    Phrase::new("Внутрь", "In"),
                    Self::Zoom { is_out: false },
                ),
            ),
            Self::Wheel { .. } => {
                let names = [
                    (1, "1 сектор", "1 spoke"),
                    (2, "2 сектора", "2 spokes"),
                    (3, "3 сектора", "3 spokes"),
                    (4, "4 сектора", "4 spokes"),
                    (8, "8 секторов", "8 spokes"),
                ];
                let wheel = |(spokes, russian, english): (u32, _, _)| {
                    let name = Phrase::new(russian, english);
                    (spokes.to_string(), name, Self::Wheel { spokes })
                };
                names.map(wheel).to_vec()
            }
            Self::Space(own) => {
                let known = own.options().into_iter();
                known
                    .map(|(code, name, own)| (code, name, Self::Space(own)))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Вариант этого перехода.
    pub fn option(self) -> Option<TransitionOption> {
        self.options()
            .into_iter()
            .find(|(_, _, kind)| *kind == self)
    }

    /// Переход по имени и варианту из запроса.
    pub fn parse(code: &str, option: Option<&str>) -> Option<Self> {
        let kind = Self::ALL.into_iter().find(|kind| kind.title().0 == code)?;
        let Some(option) = option else {
            return Some(kind);
        };
        let mut known = kind.options().into_iter();
        known.find(|(code, ..)| code == option).map(|own| own.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transition_is_found_by_its_name_and_option() {
        for kind in TransitionKind::ALL {
            let (code, _) = kind.title();
            assert_eq!(TransitionKind::parse(code, None), Some(kind));
            for (option, _, own) in kind.options() {
                assert_eq!(TransitionKind::parse(code, Some(&option)), Some(own));
                assert_eq!(own.option().unwrap().0, option);
            }
        }
        assert_eq!(TransitionKind::parse("wipe", Some("sideways")), None);
        assert_eq!(TransitionKind::parse("нет", None), None);
    }
}
