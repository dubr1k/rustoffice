//! Запись перехода `p:transition`.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_slides::{Direction, Space, Transition, TransitionKind};

use crate::read::transition::{
    MOST_STEPS, OWN, STEPS, effect_node, steps_node, transition_node, transition_nodes,
};

const COMPATIBILITY: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const LATER: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const MORPH: &str = "http://schemas.microsoft.com/office/powerpoint/2015/09/main";

/// Меняет переход существующего слайда. Звук перехода и эффект, которого
/// программа не знает, остаются.
pub(super) fn write(
    tree: &XmlTree,
    origin: Option<&Transition>,
    new: Option<&Transition>,
    patch: &mut Patch,
) {
    let known = transition_node(tree);
    let (Some(node), Some(old), Some(new)) = (known, origin, new) else {
        let xml = new.map(transition_xml).unwrap_or_default();
        match known {
            Some(node) => patch.replace(tree.span(node), xml),
            None => {
                if let Some(at) = place(tree) {
                    patch.insert(at, xml);
                }
            }
        }
        return;
    };
    let nodes = transition_nodes(tree, node);
    if old.kind == new.kind && old.steps == new.steps {
        let time = match old.duration == new.duration {
            true => Some(Vec::new()),
            false => retimed(tree, node, &nodes, new.duration),
        };
        if let Some(time) = time {
            for own in &nodes {
                let click = (!new.on_click).then_some("0");
                patch.set_attribute(tree, *own, "advClick", click);
                let after = new.after.map(|after| after.to_string());
                patch.set_attribute(tree, *own, "advTm", after.as_deref());
            }
            for (range, text) in time {
                patch.replace(range, text);
            }
            return;
        }
    }
    let mut own = nodes.iter();
    let sound = own.find_map(|node| tree.child(*node, ns::SLIDE, "sndAc"));
    let sound = sound.map_or("", |node| tree.raw(node));
    let extra = format!("{sound}{}", extensions(tree, &nodes, new));
    let effects = nodes.iter().filter_map(|node| effect_node(tree, *node));
    let effects: Vec<String> = effects.map(|node| tree.raw(node).to_owned()).collect();
    let inner = match (new.kind, effects.first(), effects.last()) {
        (Some(TransitionKind::Other), Some(first), Some(last)) => {
            Some((first.clone(), last.clone()))
        }
        _ => None,
    };
    let xml = full_xml(new, inner, &extra);
    patch.replace(tree.span(node), xml);
}

/// Замены, которые дают переходу новую длительность. `None` — нужна новая
/// запись с расширением PowerPoint 2010.
fn retimed(
    tree: &XmlTree,
    holder: NodeId,
    nodes: &[NodeId],
    duration: u32,
) -> Option<Vec<(std::ops::Range<usize>, String)>> {
    let main = *nodes.first()?;
    let known = tree.attributes(main).into_iter();
    let known = known
        .filter(|own| own.local == "dur" && own.namespace == LATER)
        .map(|own| own.value_range)
        .next();
    if let Some(range) = known {
        return Some(vec![(range, duration.to_string())]);
    }
    let start = |node: NodeId| {
        let at = tree.span(node).start + 1 + tree.qualified_name(node).len();
        at..at
    };
    // Расширение понятно там, где файл уже им пользуется.
    let is_later = holder != main || {
        let mut inner = tree.elements(main);
        inner.any(|own| tree.namespace(own) == LATER)
    };
    if let Some(p) = tree.prefix_for(main, LATER).filter(|_| is_later) {
        return Some(vec![(start(main), format!(" {p}dur=\"{duration}\""))]);
    }
    let (speed, None) = speed(duration) else {
        return None;
    };
    let speeds = nodes.iter().map(|node| {
        let own = tree.attributes(*node).into_iter();
        let mut own = own.filter(|own| own.local == "spd" && own.namespace.is_empty());
        match own.next() {
            Some(own) => (own.value_range, speed.to_owned()),
            None => (start(*node), format!(" spd=\"{speed}\"")),
        }
    });
    Some(speeds.collect())
}

/// Слово стандарта для длительности и точное значение, если слова нет.
fn speed(duration: u32) -> (&'static str, Option<u32>) {
    match duration {
        500 => ("fast", None),
        750 => ("med", None),
        1000 => ("slow", None),
        other => ("slow", Some(other)),
    }
}

/// Место перехода и шкалы: сразу после содержимого и карты цветов.
pub(super) fn place(tree: &XmlTree) -> Option<usize> {
    let root = tree.root();
    let before = ["clrMapOvr", "cSld"];
    let node = before
        .iter()
        .find_map(|name| tree.child(root, ns::SLIDE, name))?;
    Some(tree.span(node).end)
}

pub(super) fn transition_xml(own: &Transition) -> String {
    let steps = steps_xml(own);
    let extra = match steps.is_empty() {
        true => steps,
        false => format!("<p:extLst>{steps}</p:extLst>"),
    };
    full_xml(own, None, &extra)
}

/// Собственное расширение с временем шагов. Без шагов — пустая строка.
fn steps_xml(own: &Transition) -> String {
    if own.steps.is_empty() {
        return String::new();
    }
    let times = own.steps.iter().take(MOST_STEPS).map(u32::to_string);
    let times: Vec<String> = times.collect();
    let times = times.join(" ");
    format!("<p:ext uri=\"{STEPS}\"><ro:steps xmlns:ro=\"{OWN}\" times=\"{times}\"/></p:ext>")
}

/// Прежние расширения перехода с новым временем шагов.
fn extensions(tree: &XmlTree, nodes: &[NodeId], new: &Transition) -> String {
    let mut known = nodes.iter();
    let known = known.find_map(|node| tree.child(*node, ns::SLIDE, "extLst"));
    let own: Vec<NodeId> = nodes
        .iter()
        .filter_map(|node| steps_node(tree, *node))
        .collect();
    let kept = known.into_iter().flat_map(|list| tree.elements(list));
    let kept = kept.filter(|node| !own.contains(node));
    let kept: String = kept.map(|node| tree.raw(node)).collect();
    let all = kept + &steps_xml(new);
    match all.is_empty() {
        true => all,
        false => format!("<p:extLst>{all}</p:extLst>"),
    }
}

/// Запись перехода. `effects` — готовые эффекты для нового PowerPoint и для
/// старых программ, `extra` — то, что идёт после эффекта.
fn full_xml(own: &Transition, effects: Option<(String, String)>, extra: &str) -> String {
    let (speed, exact) = speed(own.duration);
    let mut attributes = format!(" spd=\"{speed}\"");
    if !own.on_click {
        attributes += " advClick=\"0\"";
    }
    if let Some(after) = own.after {
        attributes += &format!(" advTm=\"{after}\"");
    }
    let plain = |attributes: &str, inner: &str| {
        format!("<p:transition{attributes}>{inner}{extra}</p:transition>")
    };
    let Some(kind) = own.kind else {
        // Без эффекта длительность ничего не значит.
        let attributes = attributes.replacen(&format!(" spd=\"{speed}\""), "", 1);
        return match extra.is_empty() {
            true => format!("<p:transition{attributes}/>"),
            false => plain(&attributes, ""),
        };
    };
    let (main, inner) = effects.unwrap_or_else(|| (kind_xml(kind), kind_xml(kind)));
    let is_morph = kind == TransitionKind::Morph;
    let space = match kind {
        TransitionKind::Space(own) => Some(space_xml(own)),
        _ => None,
    };
    if exact.is_none() && !is_morph && space.is_none() {
        return plain(&attributes, &main);
    }
    let timed = match exact {
        Some(duration) => format!("{attributes} xmlns:p14=\"{LATER}\" p14:dur=\"{duration}\""),
        None => attributes.clone(),
    };
    let (space, content) = match is_morph {
        true => (
            format!("xmlns:p159=\"{MORPH}\" Requires=\"p159\""),
            "<p159:morph option=\"byObject\"/>".to_owned(),
        ),
        false => (
            format!("xmlns:p14=\"{LATER}\" Requires=\"p14\""),
            space.unwrap_or(main),
        ),
    };
    format!(
        "<mc:AlternateContent xmlns:mc=\"{COMPATIBILITY}\"><mc:Choice {space}>{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        plain(&timed, &content),
        plain(&attributes, &inner)
    )
}

fn kind_xml(kind: TransitionKind) -> String {
    let side = |name: &str, own: Direction, usual: Direction| match own == usual {
        true => format!("<p:{name}/>"),
        false => format!("<p:{name} dir=\"{}\"/>", own.name()),
    };
    let lines = |name: &str, is_vertical: bool| match is_vertical {
        true => format!("<p:{name} dir=\"vert\"/>"),
        false => format!("<p:{name}/>"),
    };
    let through = |name: &str, through_black: bool| match through_black {
        true => format!("<p:{name} thruBlk=\"1\"/>"),
        false => format!("<p:{name}/>"),
    };
    match kind {
        TransitionKind::Cut { through_black } => through("cut", through_black),
        TransitionKind::Fade { through_black } => through("fade", through_black),
        TransitionKind::Push(own) => side("push", own, Direction::Left),
        TransitionKind::Wipe(own) => side("wipe", own, Direction::Left),
        TransitionKind::Cover(own) => side("cover", own, Direction::Left),
        TransitionKind::Pull(own) => side("pull", own, Direction::Left),
        TransitionKind::Split {
            is_horizontal,
            is_out,
        } => format!(
            "<p:split orient=\"{}\" dir=\"{}\"/>",
            if is_horizontal { "horz" } else { "vert" },
            if is_out { "out" } else { "in" }
        ),
        TransitionKind::Blinds { is_vertical } => lines("blinds", is_vertical),
        TransitionKind::Checker { is_vertical } => lines("checker", is_vertical),
        TransitionKind::Comb { is_vertical } => lines("comb", is_vertical),
        TransitionKind::RandomBar { is_vertical } => lines("randomBar", is_vertical),
        TransitionKind::Strips(own) => side("strips", own, Direction::LeftUp),
        TransitionKind::Circle => "<p:circle/>".to_owned(),
        TransitionKind::Diamond => "<p:diamond/>".to_owned(),
        TransitionKind::Plus => "<p:plus/>".to_owned(),
        TransitionKind::Wedge => "<p:wedge/>".to_owned(),
        TransitionKind::Wheel { spokes } => format!("<p:wheel spokes=\"{spokes}\"/>"),
        TransitionKind::Zoom { is_out: true } => "<p:zoom/>".to_owned(),
        TransitionKind::Zoom { is_out: false } => "<p:zoom dir=\"in\"/>".to_owned(),
        TransitionKind::Dissolve => "<p:dissolve/>".to_owned(),
        TransitionKind::Newsflash => "<p:newsflash/>".to_owned(),
        TransitionKind::Random => "<p:random/>".to_owned(),
        // Старые программы вместо движения в пространстве покажут растворение.
        TransitionKind::Morph | TransitionKind::Space(_) | TransitionKind::Other => {
            "<p:fade/>".to_owned()
        }
    }
}

fn space_xml(own: Space) -> String {
    let plain = |name: &str, side: Direction| format!("<p14:{name} dir=\"{}\"/>", side.name());
    let prism = |side: Direction, rest: &str| {
        let side = side.name();
        format!("<p14:prism dir=\"{side}\"{rest}/>")
    };
    let leaves = |name: &str, is_vertical: bool| {
        let side = if is_vertical { "vert" } else { "horz" };
        format!("<p14:{name} dir=\"{side}\"/>")
    };
    let way = |is_out: bool| if is_out { "out" } else { "in" };
    match own {
        Space::Cube(side) => prism(side, ""),
        Space::Room(side) => prism(side, " isInverted=\"1\""),
        Space::Rotate(side) => prism(side, " isContent=\"1\""),
        Space::Orbit(side) => prism(side, " isContent=\"1\" isInverted=\"1\""),
        Space::Doors { is_vertical } => leaves("doors", is_vertical),
        Space::Window { is_vertical } => leaves("window", is_vertical),
        Space::Gallery(side) => plain("gallery", side),
        Space::Conveyor(side) => plain("conveyor", side),
        Space::Ferris(side) => plain("ferris", side),
        Space::Switch(side) => plain("switch", side),
        Space::Flip(side) => plain("flip", side),
        Space::Pan(side) => plain("pan", side),
        Space::FlyThrough { is_out, has_bounce } => {
            let bounce = if has_bounce { " hasBounce=\"1\"" } else { "" };
            format!("<p14:flythrough dir=\"{}\"{bounce}/>", way(is_out))
        }
        Space::Warp { is_out } => format!("<p14:warp dir=\"{}\"/>", way(is_out)),
        Space::Reveal {
            side,
            through_black,
        } => {
            let black = if through_black { " thruBlk=\"1\"" } else { "" };
            format!("<p14:reveal{black} dir=\"{}\"/>", side.name())
        }
        Space::Flash => "<p14:flash/>".to_owned(),
    }
}
