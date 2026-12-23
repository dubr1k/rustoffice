//! Смена слайдов: названия SMIL и виды переходов редактора.

use ro_slides::{Direction, TransitionKind};

use Direction::{Down, Left, LeftDown, LeftUp, Right, RightDown, RightUp, Up};
use TransitionKind as Kind;

/// Вид, подвид, обратное направление и переход. Первая подходящая строка
/// действует в обе стороны.
const KNOWN: [(&str, &str, bool, TransitionKind); 49] = [
    (
        "fade",
        "crossfade",
        false,
        Kind::Fade {
            through_black: false,
        },
    ),
    (
        "fade",
        "fadeOverColor",
        false,
        Kind::Fade {
            through_black: true,
        },
    ),
    (
        "barWipe",
        "fadeOverColor",
        false,
        Kind::Cut {
            through_black: true,
        },
    ),
    ("pushWipe", "fromRight", false, Kind::Push(Left)),
    ("pushWipe", "fromBottom", false, Kind::Push(Up)),
    ("pushWipe", "fromLeft", false, Kind::Push(Right)),
    ("pushWipe", "fromTop", false, Kind::Push(Down)),
    (
        "pushWipe",
        "combHorizontal",
        false,
        Kind::Comb { is_vertical: false },
    ),
    (
        "pushWipe",
        "combVertical",
        false,
        Kind::Comb { is_vertical: true },
    ),
    ("barWipe", "leftToRight", true, Kind::Wipe(Left)),
    ("barWipe", "topToBottom", true, Kind::Wipe(Up)),
    ("barWipe", "leftToRight", false, Kind::Wipe(Right)),
    ("barWipe", "topToBottom", false, Kind::Wipe(Down)),
    ("slideWipe", "fromRight", false, Kind::Cover(Left)),
    ("slideWipe", "fromBottom", false, Kind::Cover(Up)),
    ("slideWipe", "fromLeft", false, Kind::Cover(Right)),
    ("slideWipe", "fromTop", false, Kind::Cover(Down)),
    ("slideWipe", "fromBottomRight", false, Kind::Cover(LeftUp)),
    ("slideWipe", "fromBottomLeft", false, Kind::Cover(RightUp)),
    ("slideWipe", "fromTopRight", false, Kind::Cover(LeftDown)),
    ("slideWipe", "fromTopLeft", false, Kind::Cover(RightDown)),
    ("slideWipe", "fromRight", true, Kind::Pull(Left)),
    ("slideWipe", "fromBottom", true, Kind::Pull(Up)),
    ("slideWipe", "fromLeft", true, Kind::Pull(Right)),
    ("slideWipe", "fromTop", true, Kind::Pull(Down)),
    (
        "barnDoorWipe",
        "horizontal",
        false,
        Kind::Split {
            is_horizontal: true,
            is_out: true,
        },
    ),
    (
        "barnDoorWipe",
        "horizontal",
        true,
        Kind::Split {
            is_horizontal: true,
            is_out: false,
        },
    ),
    (
        "barnDoorWipe",
        "vertical",
        false,
        Kind::Split {
            is_horizontal: false,
            is_out: true,
        },
    ),
    (
        "barnDoorWipe",
        "vertical",
        true,
        Kind::Split {
            is_horizontal: false,
            is_out: false,
        },
    ),
    (
        "blindsWipe",
        "vertical",
        false,
        Kind::Blinds { is_vertical: true },
    ),
    (
        "blindsWipe",
        "horizontal",
        false,
        Kind::Blinds { is_vertical: false },
    ),
    (
        "checkerBoardWipe",
        "across",
        false,
        Kind::Checker { is_vertical: false },
    ),
    (
        "checkerBoardWipe",
        "down",
        false,
        Kind::Checker { is_vertical: true },
    ),
    (
        "randomBarWipe",
        "vertical",
        false,
        Kind::RandomBar { is_vertical: true },
    ),
    (
        "randomBarWipe",
        "horizontal",
        false,
        Kind::RandomBar { is_vertical: false },
    ),
    (
        "waterfallWipe",
        "horizontalRight",
        false,
        Kind::Strips(LeftUp),
    ),
    (
        "waterfallWipe",
        "horizontalLeft",
        false,
        Kind::Strips(RightUp),
    ),
    (
        "waterfallWipe",
        "horizontalLeft",
        true,
        Kind::Strips(LeftDown),
    ),
    (
        "waterfallWipe",
        "horizontalRight",
        true,
        Kind::Strips(RightDown),
    ),
    ("ellipseWipe", "circle", false, Kind::Circle),
    ("irisWipe", "diamond", false, Kind::Diamond),
    ("irisWipe", "rectangle", false, Kind::Zoom { is_out: true }),
    ("irisWipe", "rectangle", true, Kind::Zoom { is_out: false }),
    ("fourBoxWipe", "cornersOut", false, Kind::Plus),
    ("fanWipe", "centerTop", false, Kind::Wedge),
    ("pinWheelWipe", "oneBlade", false, Kind::Wheel { spokes: 1 }),
    ("dissolve", "", false, Kind::Dissolve),
    ("zoom", "rotateIn", false, Kind::Newsflash),
    ("random", "", false, Kind::Random),
];

const BLADES: [(&str, u32); 4] = [
    ("twoBladeVertical", 2),
    ("threeBlade", 3),
    ("fourBlade", 4),
    ("eightBlade", 8),
];

/// Переход по названиям. Незнакомый становится растворением.
pub(crate) fn read(kind: &str, subtype: &str, is_reverse: bool) -> TransitionKind {
    if kind == "pinWheelWipe"
        && let Some((_, spokes)) = BLADES.iter().find(|(name, _)| *name == subtype)
    {
        return Kind::Wheel { spokes: *spokes };
    }
    let fits = |exact: bool| {
        let mut all = KNOWN.iter();
        all.find(|(own, inner, back, _)| {
            *own == kind && (!exact || *inner == subtype && *back == is_reverse)
        })
    };
    let known = fits(true).or_else(|| fits(false));
    known.map_or(
        Kind::Fade {
            through_black: false,
        },
        |(.., own)| *own,
    )
}

/// Названия перехода. `None` — такого в OpenDocument нет.
pub(crate) fn write(own: TransitionKind) -> Option<(&'static str, &'static str, bool)> {
    if let Kind::Wheel { spokes } = own
        && let Some((name, _)) = BLADES.iter().find(|(_, count)| *count == spokes)
    {
        return Some(("pinWheelWipe", name, false));
    }
    let mut all = KNOWN.iter();
    let known = all.find(|(.., kind)| *kind == own)?;
    Some((known.0, known.1, known.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_survive() {
        for (.., own) in KNOWN {
            let (kind, subtype, is_reverse) = write(own).unwrap();
            assert_eq!(read(kind, subtype, is_reverse), own);
        }
        assert_eq!(
            read("snakeWipe", "", false),
            Kind::Fade {
                through_black: false
            }
        );
        assert_eq!(write(Kind::Morph), None);
    }
}
