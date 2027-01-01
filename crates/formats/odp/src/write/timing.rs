//! Шкала Impress с переходом страницы и командами проигрывателей.

use std::collections::HashMap;
use std::fmt::Write as _;

use ro_slides::{Effect, ShapeId, Slide};

use crate::recording;

pub(super) fn timeline(id: &str, filter: &str, sequence: &str) -> String {
    if filter.is_empty() && sequence.is_empty() {
        return String::new();
    }
    let mut xml = String::from(r#"<anim:par presentation:node-type="timing-root">"#);
    if !filter.is_empty() {
        let _ = write!(
            xml,
            r#"<anim:par smil:begin="{id}.begin">{filter}</anim:par>"#
        );
    }
    let _ = write!(
        xml,
        r#"<anim:seq presentation:node-type="main-sequence">{sequence}</anim:seq></anim:par>"#
    );
    xml
}

/// Сложные эффекты не подменяем последовательностью простых щелчков.
pub(super) fn commands(slide: &Slide, mut tracks: HashMap<ShapeId, usize>) -> Option<String> {
    let mut xml = String::new();
    for effect in slide.effects.iter().filter(|effect| slide.plays(effect)) {
        let target = tracks.remove(&effect.shape)?;
        let [action] = effect.actions.as_slice() else {
            return None;
        };
        let known = Effect {
            origin: effect.origin,
            ..recording::play(effect.shape, effect.delay, action.duration)
        };
        if *effect != known || action.duration > 86_400_000 || effect.delay > 86_400_000 {
            return None;
        }
        let seconds = f64::from(action.duration) / 1000.0;
        let delay = f64::from(effect.delay) / 1000.0;
        let _ = write!(
            xml,
            r#"<anim:par smil:begin="next" smil:fill="hold"><anim:par smil:begin="0s" smil:fill="hold"><anim:par smil:begin="{delay}s" smil:fill="hold" presentation:node-type="on-click" presentation:preset-class="media-call" presentation:preset-id=""><anim:command smil:begin="0s" smil:dur="{seconds}s" smil:fill="hold" smil:targetElement="media{target}" anim:command="play"/></anim:par></anim:par></anim:par>"#
        );
    }
    tracks.is_empty().then_some(xml)
}
