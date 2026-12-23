//! Переход к слайду из `p:transition`.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_slides::{Direction, Space, Transition, TransitionKind};

use super::shapes::COMPATIBILITY;
use super::{flag, number};

/// Расширения PowerPoint 2010 и 2015.
const LATER: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
/// Собственное расширение: время шагов анимации после репетиции.
pub(crate) const STEPS: &str = "{6E0C2B5A-8D3F-4B71-9C46-2A7F51D0E983}";
pub(crate) const OWN: &str = "urn:rustoffice:slides";
/// Больше шагов на слайде не бывает.
pub(crate) const MOST_STEPS: usize = 10_000;
const MORPH: &str = "http://schemas.microsoft.com/office/powerpoint/2015/09/main";

/// Узел перехода: сам или вместе с запасным вариантом для старых программ.
pub(crate) fn transition_node(tree: &XmlTree) -> Option<NodeId> {
    tree.elements(tree.root()).find(|node| {
        tree.is(*node, ns::SLIDE, "transition")
            || tree.is(*node, COMPATIBILITY, "AlternateContent")
                && tree
                    .descendants_named(*node, ns::SLIDE, "transition")
                    .next()
                    .is_some()
    })
}

/// Записи одного перехода: для нового PowerPoint и запасная.
pub(crate) fn transition_nodes(tree: &XmlTree, holder: NodeId) -> Vec<NodeId> {
    match tree.is(holder, ns::SLIDE, "transition") {
        true => vec![holder],
        false => tree
            .descendants_named(holder, ns::SLIDE, "transition")
            .collect(),
    }
}

/// Элемент эффекта внутри перехода.
pub(crate) fn effect_node(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let mut children = tree.elements(node);
    children.find(|child| !matches!(tree.local_name(*child), "sndAc" | "extLst"))
}

pub(super) fn transition(tree: &XmlTree) -> Option<Transition> {
    let variants = transition_nodes(tree, transition_node(tree)?);
    let main = *variants.first()?;
    // Новый эффект, которого программа не знает, заменяет запасной.
    let known = variants.iter().filter_map(|node| kind(tree, *node));
    let mut kinds: Vec<TransitionKind> = known.collect();
    kinds.sort_by_key(|kind| *kind == TransitionKind::Other);
    let speed = match tree.attribute(main, "spd").as_deref() {
        Some("slow") => 1000,
        Some("med") => 750,
        _ => 500,
    };
    let exact = tree.attribute_ns(main, LATER, "dur");
    let exact = exact.and_then(|text| text.trim().parse::<u32>().ok());
    Some(Transition {
        kind: kinds.first().copied(),
        duration: exact.unwrap_or(speed).min(60_000),
        on_click: flag(tree, main, "advClick") != Some(false),
        after: number(tree, main, "advTm"),
        steps: steps(tree, main),
    })
}

/// Запись о шагах анимации. PowerPoint хранит время только всего слайда,
/// поэтому шаги лежат в собственном расширении.
pub(crate) fn steps_node(tree: &XmlTree, transition: NodeId) -> Option<NodeId> {
    let list = tree.child(transition, ns::SLIDE, "extLst")?;
    let mut all = tree.children_named(list, ns::SLIDE, "ext");
    all.find(|node| tree.attribute(*node, "uri").as_deref() == Some(STEPS))
}

fn steps(tree: &XmlTree, transition: NodeId) -> Vec<u32> {
    let node = steps_node(tree, transition);
    let node = node.and_then(|node| tree.child(node, OWN, "steps"));
    let times = node.and_then(|node| tree.attribute(node, "times"));
    let times = times.unwrap_or_default();
    let times = times.split_ascii_whitespace().take(MOST_STEPS);
    // Одно негодное число сдвинуло бы все следующие шаги.
    times
        .map(str::parse)
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}

fn kind(tree: &XmlTree, node: NodeId) -> Option<TransitionKind> {
    let child = effect_node(tree, node)?;
    let word = |name: &str| tree.attribute(child, name);
    let side = |or: Direction| {
        let own = word("dir");
        own.and_then(|name| Direction::parse(&name)).unwrap_or(or)
    };
    let is_vertical = word("dir").as_deref() == Some("vert");
    let through_black = flag(tree, child, "thruBlk") == Some(true);
    if tree.namespace(child) == MORPH {
        return Some(match tree.local_name(child) {
            "morph" => TransitionKind::Morph,
            _ => TransitionKind::Other,
        });
    }
    if let Some(own) = space(tree, child) {
        return Some(TransitionKind::Space(own));
    }
    Some(match tree.local_name(child) {
        "cut" => TransitionKind::Cut { through_black },
        "fade" => TransitionKind::Fade { through_black },
        "push" => TransitionKind::Push(side(Direction::Left)),
        "wipe" => TransitionKind::Wipe(side(Direction::Left)),
        "cover" => TransitionKind::Cover(side(Direction::Left)),
        "pull" => TransitionKind::Pull(side(Direction::Left)),
        "split" => TransitionKind::Split {
            is_horizontal: word("orient").as_deref() != Some("vert"),
            is_out: word("dir").as_deref() != Some("in"),
        },
        "blinds" => TransitionKind::Blinds { is_vertical },
        "checker" => TransitionKind::Checker { is_vertical },
        "comb" => TransitionKind::Comb { is_vertical },
        "randomBar" => TransitionKind::RandomBar { is_vertical },
        "strips" => TransitionKind::Strips(side(Direction::LeftUp)),
        "circle" => TransitionKind::Circle,
        "diamond" => TransitionKind::Diamond,
        "plus" => TransitionKind::Plus,
        "wedge" => TransitionKind::Wedge,
        "wheel" => TransitionKind::Wheel {
            spokes: number(tree, child, "spokes").unwrap_or(4).clamp(1, 8),
        },
        "wheelReverse" => TransitionKind::Wheel { spokes: 1 },
        "zoom" => TransitionKind::Zoom {
            is_out: word("dir").as_deref() != Some("in"),
        },
        "dissolve" => TransitionKind::Dissolve,
        "newsflash" => TransitionKind::Newsflash,
        "random" => TransitionKind::Random,
        _ => TransitionKind::Other,
    })
}

/// Движение слайдов в пространстве из расширения PowerPoint 2010.
fn space(tree: &XmlTree, child: NodeId) -> Option<Space> {
    if tree.namespace(child) != LATER {
        return None;
    }
    let word = tree.attribute(child, "dir");
    let word = word.as_deref();
    let side = word.and_then(Direction::parse).unwrap_or_default();
    // Этим переходам файл разрешает только два направления.
    let turn = match side {
        Direction::Right => Direction::Right,
        _ => Direction::Left,
    };
    let is_on = |name: &str| flag(tree, child, name) == Some(true);
    let is_vertical = word == Some("vert");
    let is_out = word == Some("out");
    Some(match tree.local_name(child) {
        "prism" => match (is_on("isContent"), is_on("isInverted")) {
            (false, false) => Space::Cube(side),
            (false, true) => Space::Room(side),
            (true, false) => Space::Rotate(side),
            (true, true) => Space::Orbit(side),
        },
        "doors" => Space::Doors { is_vertical },
        "window" => Space::Window { is_vertical },
        "gallery" => Space::Gallery(turn),
        "conveyor" => Space::Conveyor(turn),
        "ferris" => Space::Ferris(turn),
        "switch" => Space::Switch(turn),
        "flip" => Space::Flip(turn),
        "pan" => Space::Pan(side),
        "flythrough" => Space::FlyThrough {
            is_out,
            has_bounce: is_on("hasBounce"),
        },
        "warp" => Space::Warp {
            // Обычное значение по схеме — наружу.
            is_out: word != Some("in"),
        },
        "reveal" => Space::Reveal {
            side: turn,
            through_black: is_on("thruBlk"),
        },
        "flash" => Space::Flash,
        _ => return None,
    })
}
