//! Переходы между слайдами.

use ro_slides::{Direction, Transition, TransitionKind};

use crate::file::Message;
use crate::lost::Loss;
use crate::paint::Keeper;

/// Дольше PowerPoint переход не показывает.
const MAX_DURATION: f64 = 59_000.0;
const MAX_DELAY: f64 = 86_400_000.0;

/// Сторона, в которую движется слайд.
fn direction(own: u64) -> Direction {
    match own {
        12 => Direction::Right,
        13 => Direction::Up,
        14 => Direction::Down,
        _ => Direction::Left,
    }
}

pub fn read(own: Message, keeper: &mut dyn Keeper) -> Option<Transition> {
    // Новые версии пишут отдельное сообщение, старые — поля рядом.
    let own = own.message(8).filter(|own| own.has(2)).unwrap_or(own);
    let effect = own.text(2)?.to_lowercase();
    let seconds = |field: u64, usual: f64, limit: f64| {
        let own = own.float(field).unwrap_or(usual);
        (own * 1000.0).clamp(0.0, limit).round() as u32
    };
    let is_automatic = own.flag(6).unwrap_or(false);
    let delay = seconds(5, 0.0, MAX_DELAY);
    if effect.is_empty() || effect.ends_with("none") {
        // Без эффекта остаётся смена слайда по времени.
        return is_automatic.then(|| Transition {
            on_click: false,
            after: Some(delay),
            ..Transition::default()
        });
    }
    let to = direction(own.number(4).unwrap_or(0));
    let has = |word: &str| effect.contains(word);
    let kind = if has("magic-move") {
        TransitionKind::Morph
    } else if has("push") {
        TransitionKind::Push(to)
    } else if has("wipe") {
        TransitionKind::Wipe(to)
    } else if has("move-in") || has("movein") {
        TransitionKind::Cover(to)
    } else if has("reveal") {
        TransitionKind::Pull(to)
    } else {
        if !has("dissolve") {
            keeper.lose(Loss::Transition);
        }
        // Растворение Keynote — плавная смена, а не россыпь точек.
        TransitionKind::Fade {
            through_black: has("black") || has("fade-through"),
        }
    };
    Some(Transition {
        kind: Some(kind),
        duration: seconds(3, 1.0, MAX_DURATION),
        on_click: !is_automatic,
        after: is_automatic.then_some(delay),
        ..Transition::default()
    })
}
