//! Щелчки с командами запуска встроенных записей Impress.

use std::collections::HashMap;

use ro_codecs::xml::NodeId;
use ro_odf::Part;
use ro_slides::{Effect, ShapeId};

use super::page::milliseconds;
use crate::recording;

/// Кнопки запускаем по порядку из main-sequence, только если на каждую
/// запись приходится ровно один шаг и у каждого шага однозначная цель.
pub(super) fn commands(
    part: &Part,
    page: NodeId,
    tracks: &[(NodeId, ShapeId)],
) -> Option<Vec<Effect>> {
    if tracks.is_empty() {
        return None;
    }
    let mut targets = HashMap::new();
    for &(node, shape) in tracks {
        let id = part
            .attribute(node, "xml:id")
            .or_else(|| part.attribute(node, "draw:id"))?;
        if id.is_empty() || targets.insert(id, shape).is_some() {
            return None;
        }
    }
    let is = |node, name: &str, value: &str| part.attribute(node, name).as_deref() == Some(value);
    let mut roots = part.children(page, "anim:par");
    let root = roots.next()?;
    if roots.next().is_some() || !is(root, "presentation:node-type", "timing-root") {
        return None;
    }
    for group in part
        .elements(root)
        .filter(|child| !part.is(*child, "anim:seq"))
    {
        if !part.is(group, "anim:par")
            || part
                .elements(group)
                .any(|node| !part.is(node, "anim:transitionFilter"))
        {
            return None;
        }
    }
    let mut sequences = part.children(root, "anim:seq");
    let sequence = sequences.next()?;
    if sequences.next().is_some() || !is(sequence, "presentation:node-type", "main-sequence") {
        return None;
    }
    let time = |node, name: &str| milliseconds(&part.attribute(node, name)?);
    let single = |node, name: &str| {
        let mut children = part.elements(node);
        let child = children.next()?;
        (children.next().is_none() && part.is(child, name)).then_some(child)
    };
    let mut output = Vec::new();
    for step in part.elements(sequence) {
        let group = single(step, "anim:par")?;
        let effect = single(group, "anim:par")?;
        let command = single(effect, "anim:command")?;
        if !part.is(step, "anim:par")
            || !is(step, "smil:begin", "next")
            || time(group, "smil:begin")? != 0
            || !is(effect, "presentation:node-type", "on-click")
            || !is(effect, "presentation:preset-class", "media-call")
            || !is(command, "anim:command", "play")
            || time(command, "smil:begin")? != 0
        {
            return None;
        }
        let target = part.attribute(command, "smil:targetElement")?;
        let id = targets.remove(&target)?;
        let delay = time(effect, "smil:begin")?;
        let duration = time(command, "smil:dur")?;
        output.push(recording::play(id, delay, duration));
    }
    targets.is_empty().then_some(output)
}
