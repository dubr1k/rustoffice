//! Переход при появлении слайда.

use ro_odraw::Record;
use ro_slides::{Direction, Transition, TransitionKind as Kind};

use crate::ids;

#[derive(Debug, Default)]
pub(super) struct Change {
    pub transition: Option<Transition>,
    pub is_hidden: bool,
    pub has_sound: bool,
}

pub(super) fn read(slide: &Record) -> Change {
    let atom = slide.child(ids::TRANSITION);
    atom.and_then(|own| parse(&own)).unwrap_or_default()
}

fn parse(atom: &Record) -> Option<Change> {
    let mut input = atom.input();
    let wait = input.i32()?;
    input.skip(4)?;
    let [side, kind] = input.array()?;
    let flags = input.u16()?;
    let speed = input.u8()?;
    let has = |bit: u16| flags >> bit & 1 != 0;
    let kind = self::kind(kind, side);
    let after = has(10).then(|| wait.clamp(0, 86_399_000) as u32);
    let is_usual = kind.is_none() && after.is_none() && has(0);
    Some(Change {
        transition: (!is_usual).then(|| Transition {
            kind,
            duration: match speed {
                0 => 750,
                1 => 500,
                _ => 250,
            },
            on_click: has(0),
            after,
            steps: Vec::new(),
        }),
        is_hidden: has(2),
        has_sound: has(4),
    })
}

fn kind(kind: u8, side: u8) -> Option<Kind> {
    let direction = match side {
        1 => Direction::Up,
        2 => Direction::Right,
        3 => Direction::Down,
        4 => Direction::LeftUp,
        5 => Direction::RightUp,
        6 => Direction::LeftDown,
        7 => Direction::RightDown,
        _ => Direction::Left,
    };
    let is_second = side == 1;
    Some(match kind {
        0 if side == 0 => return None,
        0 => Kind::Cut {
            through_black: true,
        },
        1 => Kind::Random,
        2 => Kind::Blinds {
            is_vertical: !is_second,
        },
        3 => Kind::Checker {
            is_vertical: is_second,
        },
        4 => Kind::Cover(direction),
        5 => Kind::Dissolve,
        6 => Kind::Fade {
            through_black: true,
        },
        7 => Kind::Pull(direction),
        8 => Kind::RandomBar {
            is_vertical: is_second,
        },
        9 => Kind::Strips(direction),
        10 => Kind::Wipe(direction),
        11 => Kind::Zoom { is_out: !is_second },
        13 => Kind::Split {
            is_horizontal: side < 2,
            is_out: side.is_multiple_of(2),
        },
        17 => Kind::Diamond,
        18 => Kind::Plus,
        19 => Kind::Wedge,
        20 => Kind::Push(direction),
        21 => Kind::Comb {
            is_vertical: is_second,
        },
        22 => Kind::Newsflash,
        23 => Kind::Fade {
            through_black: false,
        },
        26 => Kind::Wheel {
            spokes: u32::from(side.clamp(1, 8)),
        },
        27 => Kind::Circle,
        255 => return None,
        _ => Kind::Other,
    })
}
