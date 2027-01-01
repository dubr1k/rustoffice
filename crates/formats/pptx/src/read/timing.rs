//! Анимация слайда из `p:timing`.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::look::Context;
use ro_opc::ns;
use ro_slides::{
    Action, Change, Effect, EffectClass, FOREVER, Gap, Key, Lettering, Part, Playback, Shape,
    ShapeId, Start, TextUnit, Value,
};

use super::{flag, number};

/// Наибольшее число эффектов. Запись приходит из чужого файла.
const LIMIT: usize = 10_000;

/// Узлы эффектов в порядке воспроизведения. Порядок одинаков при чтении и
/// записи.
pub(crate) fn effect_nodes(tree: &XmlTree) -> Vec<(NodeId, Option<ShapeId>)> {
    let Some(timing) = tree.child(tree.root(), ns::SLIDE, "timing") else {
        return Vec::new();
    };
    // Вложенная последовательность с собственным условием запуска не
    // дублирует свои эффекты у родителя. Проходим XML в порядке записи,
    // сохраняя конец диапазона и кнопку каждой активной последовательности.
    let mut sequences: Vec<(usize, Option<ShapeId>)> = Vec::new();
    let mut output = Vec::new();
    for node in tree.descendants_named(timing, ns::SLIDE, "cTn") {
        let span = tree.span(node);
        while sequences.last().is_some_and(|(end, _)| *end <= span.start) {
            sequences.pop();
        }
        if tree
            .parent(node)
            .is_some_and(|owner| tree.is(owner, ns::SLIDE, "seq"))
        {
            if tree.attribute(node, "nodeType").as_deref() == Some("mainSeq") {
                sequences.push((span.end, None));
            } else if let Some(button) = trigger(tree, node) {
                sequences.push((span.end, Some(button)));
            }
        } else if let Some(&(_, button)) = sequences.last()
            && tree.attribute(node, "presetClass").is_some()
            && start(tree, node).is_some()
        {
            output.push((node, button));
            if output.len() == LIMIT {
                break;
            }
        }
    }
    output
}

/// В условии запуска тоже бывает spTgt. Проигрыватель указан непосредственно
/// в cMediaNode, а не в списке условий его узла времени.
pub(crate) fn player(tree: &XmlTree, node: NodeId) -> Option<ShapeId> {
    let target = tree.path(node, ns::SLIDE, &["tgtEl", "spTgt"])?;
    number(tree, target, "spid").map(ShapeId)
}

/// Узнаёт, как играют записи: громкость, повтор и закадровый голос.
pub(super) fn playback(tree: &XmlTree, shapes: &mut [Shape]) {
    let timing = tree.child(tree.root(), ns::SLIDE, "timing").into_iter();
    let nodes = timing.flat_map(|timing| tree.descendants_named(timing, ns::SLIDE, "cMediaNode"));
    for node in nodes {
        let Some(id) = player(tree, node) else {
            continue;
        };
        let own = shapes.iter_mut().find(|shape| shape.id == id);
        let Some(track) = own.and_then(|shape| shape.track.as_mut()) else {
            continue;
        };
        let is_on = |node: NodeId, name: &str| flag(tree, node, name) == Some(true);
        track.is_narration |= tree
            .parent(node)
            .is_some_and(|node| is_on(node, "isNarration"));
        let time = tree.child(node, ns::SLIDE, "cTn");
        let count = time.and_then(|node| tree.attribute(node, "repeatCount"));
        track.playback = Playback {
            volume: match is_on(node, "mute") {
                true => 0,
                // Без записи громкость половинная.
                false => {
                    ratio(tree, node, "vol").map_or(50_000, |own| own.clamp(0, 100_000) as u32)
                }
            },
            loops: count.as_deref() == Some("indefinite"),
            hides: flag(tree, node, "showWhenStopped") == Some(false),
            ..track.playback
        };
    }
}

/// Фигура, щелчок по которой запускает последовательность.
fn trigger(tree: &XmlTree, node: NodeId) -> Option<ShapeId> {
    let list = tree.child(node, ns::SLIDE, "stCondLst")?;
    let target = tree.descendants_named(list, ns::SLIDE, "spTgt").next()?;
    number(tree, target, "spid").map(ShapeId)
}

fn start(tree: &XmlTree, node: NodeId) -> Option<Start> {
    Some(match tree.attribute(node, "nodeType")?.as_ref() {
        "clickEffect" => Start::Click,
        "withEffect" => Start::With,
        "afterEffect" => Start::After,
        _ => return None,
    })
}

pub(super) fn effects(context: &Context<'_>) -> Vec<Effect> {
    let nodes = effect_nodes(context.tree).into_iter().enumerate();
    nodes
        .filter_map(|(index, (node, trigger))| {
            Some(Effect {
                origin: Some(index as u32),
                trigger,
                ..effect(context, node)?
            })
        })
        .collect()
}

fn effect(context: &Context<'_>, node: NodeId) -> Option<Effect> {
    let tree = context.tree;
    let mut actions = Vec::new();
    collect(context, node, &[], &mut actions);
    let actions = actions.into_iter().map(|(action, _)| action).collect();
    // Условие нажатия может ссылаться на другую фигуру. Сначала ищем
    // собственную цель действия, в том числе у вложенных групп.
    let target = tree
        .descendants_named(node, ns::SLIDE, "cBhvr")
        .find_map(|behavior| tree.path(behavior, ns::SLIDE, &["tgtEl", "spTgt"]))
        .or_else(|| tree.descendants_named(node, ns::SLIDE, "spTgt").next())?;
    let shape = ShapeId(number(tree, target, "spid")?);
    Some(Effect {
        shape,
        part: part(tree, target),
        class: match tree.attribute(node, "presetClass")?.as_ref() {
            "exit" => EffectClass::Exit,
            "emph" => EffectClass::Emphasis,
            "path" => EffectClass::Path,
            "mediacall" => EffectClass::Media,
            _ => EffectClass::Entrance,
        },
        preset: number(tree, node, "presetID").unwrap_or(0),
        variant: number(tree, node, "presetSubtype").unwrap_or(0),
        start: start(tree, node)?,
        delay: delay(tree, node),
        group: number(tree, node, "grpId"),
        letters: lettering(tree, node),
        actions,
        ..Effect::default()
    })
}

/// Показ по словам или буквам. Запись для целого объекта ничего не меняет.
fn lettering(tree: &XmlTree, node: NodeId) -> Option<Lettering> {
    let node = tree.child(node, ns::SLIDE, "iterate")?;
    let unit = match tree.attribute(node, "type")?.as_ref() {
        "wd" => TextUnit::Word,
        "lt" => TextUnit::Letter,
        _ => return None,
    };
    let time = tree.child(node, ns::SLIDE, "tmAbs");
    let time = time.and_then(|node| number(tree, node, "val"));
    let share = tree.child(node, ns::SLIDE, "tmPct");
    let share = share.and_then(|node| ratio(tree, node, "val"));
    Some(Lettering {
        unit,
        gap: match time {
            Some(time) => Gap::Time(time),
            None => Gap::Share(share.unwrap_or(0).max(0) as u32),
        },
        is_backward: flag(tree, node, "backwards") == Some(true),
    })
}

fn part(tree: &XmlTree, target: NodeId) -> Part {
    if tree.child(target, ns::SLIDE, "bg").is_some() {
        return Part::Background;
    }
    let text = tree.child(target, ns::SLIDE, "txEl");
    let range = text.and_then(|node| tree.child(node, ns::SLIDE, "pRg"));
    let ends = range.and_then(|node| Some((number(tree, node, "st")?, number(tree, node, "end")?)));
    ends.map_or(Part::Whole, |(from, to)| Part::Paragraphs(from, to))
}

/// Задержка начала узла в миллисекундах.
pub(crate) fn delay(tree: &XmlTree, node: NodeId) -> u32 {
    let list = tree.child(node, ns::SLIDE, "stCondLst");
    let first = list.and_then(|list| tree.child(list, ns::SLIDE, "cond"));
    first
        .and_then(|node| number(tree, node, "delay"))
        .unwrap_or(0)
}

/// Где записано время действия.
#[derive(Clone)]
pub(crate) struct ActionPlace {
    pub time: NodeId,
    /// Вложенные группы, задержки которых сдвигают действие.
    pub groups: Vec<NodeId>,
}

/// Места действий эффекта в том же порядке, что и сами действия.
pub(crate) fn action_places(tree: &XmlTree, node: NodeId) -> Vec<ActionPlace> {
    let mut output = Vec::new();
    collect(&Context::new(tree, &|_| None), node, &[], &mut output);
    output.into_iter().map(|(_, place)| place).collect()
}

/// Собирает действия узла. Вложенные группы сдвигают начало своих действий.
fn collect(
    context: &Context<'_>,
    node: NodeId,
    groups: &[NodeId],
    output: &mut Vec<(Action, ActionPlace)>,
) {
    let tree = context.tree;
    let begin = groups.iter().fold(0_u32, |begin, group| {
        begin.saturating_add(delay(tree, *group))
    });
    let list = tree.child(node, ns::SLIDE, "childTnLst");
    for child in list.into_iter().flat_map(|list| tree.elements(list)) {
        let name = tree.local_name(child);
        if matches!(name, "par" | "seq") && groups.len() < 8 {
            if let Some(own) = tree.child(child, ns::SLIDE, "cTn") {
                let groups: Vec<NodeId> = groups.iter().copied().chain([own]).collect();
                collect(context, own, &groups, output);
            }
            continue;
        }
        let behavior = tree.child(child, ns::SLIDE, "cBhvr");
        let time = behavior.and_then(|node| tree.child(node, ns::SLIDE, "cTn"));
        let (Some(behavior), Some(time)) = (behavior, time) else {
            continue;
        };
        for change in changes(context, child, behavior) {
            let mut action = timing(tree, time, change);
            action.begin = action.begin.saturating_add(begin);
            let groups = groups.to_vec();
            output.push((action, ActionPlace { time, groups }));
        }
    }
}

/// Время действия: длительность, повторы, разгон.
fn timing(tree: &XmlTree, node: NodeId, change: Change) -> Action {
    let time = |name: &str| match tree.attribute(node, name).as_deref() {
        Some("indefinite") => Some(FOREVER),
        Some(value) => value.trim().parse::<u32>().ok(),
        None => None,
    };
    let share = |name: &str| ratio(tree, node, name).unwrap_or(0).clamp(0, 100_000) as u32;
    let pace = tree.attribute(node, "tmFilter").map(|text| {
        let pairs = text.split(';').filter_map(|pair| {
            let (at, value) = pair.split_once(',')?;
            Some((finite(at)?, finite(value)?))
        });
        pairs.collect::<Vec<(f64, f64)>>()
    });
    Action {
        change,
        begin: delay(tree, node),
        duration: time("dur").unwrap_or(1),
        repeat: time("repeatCount").unwrap_or(1000).max(1),
        reverses: flag(tree, node, "autoRev") == Some(true),
        accelerate: share("accel"),
        decelerate: share("decel"),
        holds: matches!(
            tree.attribute(node, "fill").as_deref(),
            Some("hold" | "freeze")
        ),
        pace: pace.unwrap_or_default(),
    }
}

fn changes(context: &Context<'_>, node: NodeId, behavior: NodeId) -> Vec<Change> {
    let tree = context.tree;
    let names = tree.child(behavior, ns::SLIDE, "attrNameLst");
    let names = names.into_iter().flat_map(|list| {
        let all = tree.children_named(list, ns::SLIDE, "attrName");
        all.map(|name| tree.text(name)).collect::<Vec<_>>()
    });
    let names: Vec<String> = names.collect();
    let text = |name: &str| tree.attribute(node, name).map(|text| text.into_owned());
    let each = |make: &dyn Fn(String) -> Option<Change>| -> Vec<Change> {
        names.iter().cloned().filter_map(make).collect()
    };
    match tree.local_name(node) {
        "set" => {
            let to = tree.child(node, ns::SLIDE, "to");
            let value = to.and_then(|node| value(context, node));
            each(&|attribute| {
                Some(Change::Set {
                    attribute,
                    value: value.clone()?,
                })
            })
        }
        "anim" => {
            let list = tree.child(node, ns::SLIDE, "tavLst");
            let keys = list.map(|list| keys(context, list)).unwrap_or_default();
            let is_discrete = text("calcmode").as_deref() == Some("discrete");
            each(&|attribute| {
                let mut keys = keys.clone();
                if keys.is_empty() {
                    keys = ends(&attribute, text("from"), text("to"), text("by"))?;
                }
                if is_discrete {
                    keys = stepped(keys);
                }
                Some(Change::Animate { attribute, keys })
            })
        }
        "animEffect" => {
            let Some(filter) = text("filter") else {
                return Vec::new();
            };
            let is_out = text("transition").as_deref() == Some("out");
            // Через точку с запятой записаны замены для старых программ.
            let name = filter.split(';').next().unwrap_or_default().to_owned();
            vec![Change::Filter { name, is_out }]
        }
        "animMotion" => {
            let point = |name: &str| {
                let node = tree.child(node, ns::SLIDE, name)?;
                Some((ratio(tree, node, "x")?, ratio(tree, node, "y")?))
            };
            let path = text("path").or_else(|| {
                let (x, y) = point("by").or_else(|| point("to"))?;
                let (x, y) = (f64::from(x) / 100_000.0, f64::from(y) / 100_000.0);
                Some(format!("M 0 0 L {x} {y} E"))
            });
            path.map(|path| Change::Move { path }).into_iter().collect()
        }
        "animScale" => {
            let size = |name: &str| {
                let node = tree.child(node, ns::SLIDE, name)?;
                Some((ratio(tree, node, "x")?, ratio(tree, node, "y")?))
            };
            let whole = (100_000, 100_000);
            let to = size("to").or_else(|| size("by"));
            let from = size("from").unwrap_or(whole);
            to.map(|to| Change::Scale { from, to })
                .into_iter()
                .collect()
        }
        "animRot" => {
            let angle = |name: &str| number::<i64>(tree, node, name);
            let from = angle("from").unwrap_or(0);
            let to = angle("to").or_else(|| angle("by").map(|by| from.saturating_add(by)));
            to.map(|to| Change::Turn { from, to }).into_iter().collect()
        }
        "animClr" => {
            let to = tree.child(node, ns::SLIDE, "to");
            let to = to.and_then(|node| context.color_in(node));
            each(&|attribute| {
                Some(Change::Tint {
                    attribute,
                    to: to.clone()?,
                })
            })
        }
        "cmd" => text("cmd")
            .map(|name| Change::Command { name })
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// Обычное число. Запись вроде `NaN` смысла не имеет.
fn finite(text: &str) -> Option<f64> {
    let number = text.trim().parse::<f64>().ok()?;
    number.is_finite().then_some(number)
}

/// Доля в стотысячных. Бывает записана и с процентами.
fn ratio(tree: &XmlTree, node: NodeId, name: &str) -> Option<i32> {
    let text = tree.attribute(node, name)?;
    match text.trim().strip_suffix('%') {
        Some(percent) => Some((finite(percent)? * 1000.0).round() as i32),
        None => text.trim().parse().ok(),
    }
}

fn value(context: &Context<'_>, node: NodeId) -> Option<Value> {
    let tree = context.tree;
    let child = tree.elements(node).next()?;
    let text = tree.attribute(child, "val");
    Some(match tree.local_name(child) {
        "strVal" => Value::Text(text?.into_owned()),
        "fltVal" | "intVal" => Value::Number(finite(&text?)?),
        "boolVal" => Value::Flag(matches!(text?.as_ref(), "1" | "true")),
        "clrVal" => Value::Color(context.color_in(child)?),
        _ => return None,
    })
}

fn keys(context: &Context<'_>, list: NodeId) -> Vec<Key> {
    let tree = context.tree;
    let nodes = tree.children_named(list, ns::SLIDE, "tav");
    let mut keys: Vec<Key> = nodes
        .filter_map(|node| {
            let formula = tree.attribute(node, "fmla");
            let own = tree.child(node, ns::SLIDE, "val");
            Some(Key {
                at: ratio(tree, node, "tm").unwrap_or(0).clamp(0, 100_000) as u32,
                value: value(context, own?)?,
                formula: formula
                    .map(|text| text.into_owned())
                    .filter(|text| !text.trim().is_empty()),
            })
        })
        .collect();
    keys.sort_by_key(|key| key.at);
    keys
}

/// Ключи по атрибутам `from`, `to` и `by`.
fn ends(
    attribute: &str,
    from: Option<String>,
    to: Option<String>,
    by: Option<String>,
) -> Option<Vec<Key>> {
    let own = format!("#{}", attribute.trim_start_matches('#'));
    let from = from.unwrap_or(own);
    let to = to.or_else(|| by.map(|by| format!("({from})+({by})")))?;
    let key = |at: u32, text: String| Key {
        at,
        value: Value::Text(text),
        formula: None,
    };
    Some(vec![key(0, from), key(100_000, to)])
}

/// Значение держится до следующего ключа и меняется скачком.
fn stepped(keys: Vec<Key>) -> Vec<Key> {
    let mut output: Vec<Key> = Vec::with_capacity(keys.len() * 2);
    for key in keys {
        if let Some(last) = output.last().cloned()
            && key.at > last.at + 1
        {
            output.push(Key {
                at: key.at - 1,
                ..last
            });
        }
        output.push(key);
    }
    output
}
