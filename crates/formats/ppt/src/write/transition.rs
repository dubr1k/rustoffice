//! Смена слайдов и скрытие.

use ro_codecs::bytes::Put;
use ro_slides::{Direction, Transition, TransitionKind as Kind};

use super::records::atom;
use crate::ids;

/// Запись о смене слайда. Второе значение — переход записан приближённо.
pub fn write(own: Option<&Transition>, is_hidden: bool) -> (Vec<u8>, bool) {
    if own.is_none() && !is_hidden {
        return (Vec::new(), false);
    }
    let usual = Transition::default();
    let own = own.unwrap_or(&usual);
    let known = own.kind.map(kind);
    let is_rough = matches!(known, Some(None));
    let (kind, side) = known.map_or((0, 0), |own| own.unwrap_or((23, 0)));
    let mut data = Vec::new();
    data.put_u32(own.after.unwrap_or(0).min(86_399_000));
    // Звука нет.
    data.put_u32(0);
    data.put(&[side, kind]);
    let flags =
        u16::from(own.on_click) | u16::from(is_hidden) << 2 | u16::from(own.after.is_some()) << 10;
    data.put_u16(flags);
    let speed = match own.duration {
        ..400 => 2,
        400..650 => 1,
        _ => 0,
    };
    data.put(&[speed, 0, 0, 0]);
    (atom(ids::TRANSITION, 0, &data), is_rough)
}

/// Номер перехода и его вариант.
fn kind(own: Kind) -> Option<(u8, u8)> {
    Some(match own {
        Kind::Cut { through_black } => (0, u8::from(through_black)),
        Kind::Random => (1, 0),
        Kind::Blinds { is_vertical } => (2, u8::from(!is_vertical)),
        Kind::Checker { is_vertical } => (3, u8::from(is_vertical)),
        Kind::Cover(own) => (4, side(own)),
        Kind::Dissolve => (5, 0),
        Kind::Fade {
            through_black: true,
        } => (6, 0),
        Kind::Pull(own) => (7, side(own)),
        Kind::RandomBar { is_vertical } => (8, u8::from(is_vertical)),
        // Лестница идёт только из угла.
        Kind::Strips(own) => (9, side(own).max(4)),
        Kind::Wipe(own) => (10, side(own) & 3),
        Kind::Zoom { is_out } => (11, u8::from(!is_out)),
        Kind::Split {
            is_horizontal,
            is_out,
        } => (13, u8::from(!is_horizontal) << 1 | u8::from(!is_out)),
        Kind::Diamond => (17, 0),
        Kind::Plus => (18, 0),
        Kind::Wedge => (19, 0),
        Kind::Push(own) => (20, side(own) & 3),
        Kind::Comb { is_vertical } => (21, u8::from(is_vertical)),
        Kind::Newsflash => (22, 0),
        Kind::Fade {
            through_black: false,
        } => (23, 0),
        Kind::Wheel { spokes } => (26, spokes.clamp(1, 8) as u8),
        Kind::Circle => (27, 0),
        Kind::Morph | Kind::Space(_) | Kind::Other => return None,
    })
}

fn side(own: Direction) -> u8 {
    match own {
        Direction::Left => 0,
        Direction::Up => 1,
        Direction::Right => 2,
        Direction::Down => 3,
        Direction::LeftUp => 4,
        Direction::RightUp => 5,
        Direction::LeftDown => 6,
        Direction::RightDown => 7,
    }
}
