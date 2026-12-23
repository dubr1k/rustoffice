//! Кадр перехода: где и насколько видны прежний и новый слайд.

use ro_slides::{Direction, TransitionKind};

use crate::mask::{Area, mask};
use crate::sheet::Sheet;
use crate::space;

/// Один из двух слайдов во время перехода.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// Сдвиг в долях слайда.
    pub shift: (f64, f64),
    pub scale: f64,
    pub opacity: f64,
    /// Видимые части. `None` — слайд виден целиком.
    pub areas: Option<Vec<Area>>,
    /// Части слайда в пространстве. Сдвиг, размер и видимые части с ними не
    /// действуют.
    pub sheets: Vec<Sheet>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            shift: (0.0, 0.0),
            scale: 1.0,
            opacity: 1.0,
            areas: None,
            sheets: Vec::new(),
        }
    }
}

/// Слои кадра. Без слоя слайда не видно, под ними чёрный фон.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frame {
    pub old: Option<Layer>,
    pub new: Option<Layer>,
    /// Прежний слайд лежит поверх нового.
    pub is_old_above: bool,
    /// Слои — только содержимое, а фон нового слайда проявлен на эту долю.
    pub paper: Option<f64>,
    /// Непрозрачность белой вспышки поверх слоёв.
    pub flash: f64,
}

/// Переходы, из которых выбирает случайный.
const CHOICE: [TransitionKind; 10] = [
    TransitionKind::Fade {
        through_black: false,
    },
    TransitionKind::Push(Direction::Left),
    TransitionKind::Wipe(Direction::Left),
    TransitionKind::Split {
        is_horizontal: false,
        is_out: true,
    },
    TransitionKind::Blinds { is_vertical: false },
    TransitionKind::Checker { is_vertical: false },
    TransitionKind::Circle,
    TransitionKind::Wheel { spokes: 1 },
    TransitionKind::Cover(Direction::Up),
    TransitionKind::Dissolve,
];

fn moved((x, y): (f64, f64), share: f64) -> Layer {
    Layer {
        shift: (x * share, y * share),
        ..Layer::default()
    }
}

/// Кадр на доле `share` перехода. `seed` определяет случайный переход.
pub fn frame(kind: TransitionKind, share: f64, seed: usize) -> Frame {
    let share = share.clamp(0.0, 1.0);
    let whole = Some(Layer::default());
    let fading = |opacity: f64| {
        Some(Layer {
            opacity,
            ..Layer::default()
        })
    };
    let opened = |name: &str| Frame {
        old: Some(Layer::default()),
        new: Some(Layer {
            areas: Some(mask(name, share)),
            ..Layer::default()
        }),
        is_old_above: false,
        ..Frame::default()
    };
    let bars = |name: &str, is_vertical: bool| {
        let side = if is_vertical {
            "vertical"
        } else {
            "horizontal"
        };
        opened(&format!("{name}({side})"))
    };
    match kind {
        TransitionKind::Cut { through_black } => Frame {
            new: whole.filter(|_| !through_black || share >= 0.5),
            ..Frame::default()
        },
        TransitionKind::Fade {
            through_black: true,
        } => match share < 0.5 {
            true => Frame {
                old: fading(1.0 - share * 2.0),
                ..Frame::default()
            },
            false => Frame {
                new: fading(share * 2.0 - 1.0),
                ..Frame::default()
            },
        },
        TransitionKind::Fade { .. } | TransitionKind::Morph | TransitionKind::Other => Frame {
            old: whole,
            new: fading(share),
            is_old_above: false,
            ..Frame::default()
        },
        TransitionKind::Push(side) => {
            let (x, y) = side.shift();
            let share = smooth(share);
            Frame {
                old: Some(moved((x, y), share)),
                new: Some(moved((-x, -y), 1.0 - share)),
                is_old_above: false,
                ..Frame::default()
            }
        }
        // Край, от которого открывается слайд, противоположен движению.
        TransitionKind::Wipe(side) => opened(match side {
            Direction::Left | Direction::LeftUp | Direction::LeftDown => "wipe(right)",
            Direction::Right | Direction::RightUp | Direction::RightDown => "wipe(left)",
            Direction::Up => "wipe(down)",
            Direction::Down => "wipe(up)",
        }),
        TransitionKind::Cover(side) => {
            let (x, y) = side.shift();
            Frame {
                old: whole,
                new: Some(moved((-x, -y), 1.0 - smooth(share))),
                is_old_above: false,
                ..Frame::default()
            }
        }
        TransitionKind::Pull(side) => Frame {
            old: Some(moved(side.shift(), smooth(share))),
            new: whole,
            is_old_above: true,
            ..Frame::default()
        },
        TransitionKind::Split {
            is_horizontal,
            is_out,
        } => {
            let way = if is_out { "out" } else { "in" };
            let side = if is_horizontal {
                "Horizontal"
            } else {
                "Vertical"
            };
            opened(&format!("barn({way}{side})"))
        }
        TransitionKind::Blinds { is_vertical } => bars("blinds", is_vertical),
        TransitionKind::Comb { is_vertical } => bars("comb", is_vertical),
        TransitionKind::RandomBar { is_vertical } => bars("randombar", is_vertical),
        TransitionKind::Checker { is_vertical } => opened(if is_vertical {
            "checkerboard(down)"
        } else {
            "checkerboard(across)"
        }),
        TransitionKind::Strips(side) => opened(match side {
            Direction::RightDown => "strips(downRight)",
            Direction::RightUp => "strips(upRight)",
            Direction::LeftUp | Direction::Up => "strips(upLeft)",
            _ => "strips(downLeft)",
        }),
        TransitionKind::Circle => opened("circle(out)"),
        TransitionKind::Diamond => opened("diamond(out)"),
        TransitionKind::Plus => opened("plus(out)"),
        TransitionKind::Wedge => opened("wedge"),
        TransitionKind::Wheel { spokes } => opened(&format!("wheel({spokes})")),
        TransitionKind::Zoom { is_out: true } => opened("box(out)"),
        TransitionKind::Zoom { is_out: false } => opened("box(in)"),
        TransitionKind::Dissolve => opened("dissolve"),
        TransitionKind::Newsflash => Frame {
            old: whole,
            new: Some(Layer {
                scale: smooth(share).max(0.01),
                ..Layer::default()
            }),
            is_old_above: false,
            ..Frame::default()
        },
        TransitionKind::Space(own) => space::frame(own, share),
        TransitionKind::Random => frame(CHOICE[seed % CHOICE.len()], share, seed),
    }
}

/// Плавное начало и конец движения.
pub(crate) fn smooth(share: f64) -> f64 {
    share * share * (3.0 - 2.0 * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transition_ends_with_the_whole_new_slide() {
        let kinds = CHOICE.into_iter().chain([
            TransitionKind::Cut {
                through_black: true,
            },
            TransitionKind::Fade {
                through_black: true,
            },
            TransitionKind::Pull(Direction::RightDown),
            TransitionKind::Comb { is_vertical: true },
            TransitionKind::RandomBar { is_vertical: false },
            TransitionKind::Strips(Direction::LeftUp),
            TransitionKind::Diamond,
            TransitionKind::Plus,
            TransitionKind::Wedge,
            TransitionKind::Zoom { is_out: false },
            TransitionKind::Newsflash,
            TransitionKind::Random,
            TransitionKind::Morph,
            TransitionKind::Other,
        ]);
        for (seed, kind) in kinds.enumerate() {
            let end = frame(kind, 1.0, seed);
            let new = end.new.unwrap();
            assert!(
                (new.shift, new.scale, new.opacity) == ((0.0, 0.0), 1.0, 1.0),
                "{kind:?}"
            );
            assert!(
                new.areas.is_none_or(|areas| areas == [Area::WHOLE]),
                "{kind:?}"
            );
            let covered = end.old.filter(|_| end.is_old_above);
            assert!(
                covered.is_none_or(|old| old.shift != (0.0, 0.0)),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn pushed_slides_touch_each_other() {
        let middle = frame(TransitionKind::Push(Direction::Left), 0.25, 0);
        let (old, new) = (middle.old.unwrap(), middle.new.unwrap());
        assert!(old.shift.0 < 0.0 && new.shift.0 > 0.0);
        assert!((new.shift.0 - old.shift.0 - 1.0).abs() < 1e-9);
    }
}
