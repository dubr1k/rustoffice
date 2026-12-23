//! Временная шкала слайда: `p:timing`.
//!
//! Неизменённый эффект переносится исходным XML, новый собирается из действий.
//! Номера узлов времени раздаются заново: на слайде они не повторяются.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_drawing::look::color_xml;
use ro_opc::ns;
use ro_slides::{
    Action, Change, Effect, EffectClass, FOREVER, Gap, Lettering, Part, Shape, ShapeId, ShapeKind,
    Slide, Start, TextUnit, Value,
};

use crate::read::number;
use crate::read::timing::{action_places, delay, effect_nodes};

/// Слайд файла, из которого берутся неизменённые эффекты.
pub(super) struct Source<'a> {
    pub tree: &'a XmlTree,
    pub effects: &'a [Effect],
}

struct Writer<'a> {
    slide: &'a Slide,
    source: Option<Source<'a>>,
    nodes: Vec<(NodeId, Option<ShapeId>)>,
    next: u32,
    /// Занятые номера сборки абзацев по фигурам.
    groups: HashMap<ShapeId, HashSet<u32>>,
    /// Записи `bldLst` в порядке появления.
    builds: Vec<String>,
    built: HashSet<(ShapeId, u32)>,
}

/// Эффекты фигур, которые ещё есть на слайде.
pub(super) fn alive(slide: &Slide, effects: &[Effect]) -> Vec<Effect> {
    let own = effects.iter();
    own.filter(|effect| slide.plays(effect)).cloned().collect()
}

/// XML шкалы. Пустая строка — анимации нет.
pub(super) fn timing_xml(slide: &Slide, source: Option<Source<'_>>) -> String {
    let nodes = source
        .as_ref()
        .map(|source| effect_nodes(source.tree))
        .unwrap_or_default();
    let mut writer = Writer {
        slide,
        source,
        nodes,
        next: 1,
        groups: HashMap::new(),
        builds: Vec::new(),
        built: HashSet::new(),
    };
    writer.write()
}

impl Writer<'_> {
    fn id(&mut self) -> u32 {
        let id = self.next;
        self.next += 1;
        id
    }

    fn write(&mut self) -> String {
        let effects = alive(self.slide, &self.slide.effects);
        let kept: Vec<&Effect> = effects.iter().filter(|own| self.is_kept(own)).collect();
        for effect in kept {
            let known = self.groups.entry(effect.shape).or_default();
            known.extend(effect.group);
        }
        let root = self.id();
        let mut content = String::new();
        let main: Vec<&Effect> = effects.iter().filter(|own| own.trigger.is_none()).collect();
        if !main.is_empty() {
            content += &self.sequence(&main, None);
        }
        let mut triggers: Vec<ShapeId> = Vec::new();
        for trigger in effects.iter().filter_map(|effect| effect.trigger) {
            if !triggers.contains(&trigger) {
                triggers.push(trigger);
            }
        }
        for trigger in triggers {
            let own = effects.iter().filter(|own| own.trigger == Some(trigger));
            content += &self.sequence(&own.collect::<Vec<_>>(), Some(trigger));
        }
        content += &self.media();
        if content.is_empty() {
            return String::new();
        }
        self.keep_builds();
        let builds = match self.builds.is_empty() {
            true => String::new(),
            false => format!("<p:bldLst>{}</p:bldLst>", self.builds.concat()),
        };
        format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"{root}\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\">\
             <p:childTnLst>{content}</p:childTnLst></p:cTn></p:par></p:tnLst>{builds}</p:timing>"
        )
    }

    /// Главная последовательность или та, которую запускает щелчок по фигуре.
    fn sequence(&mut self, effects: &[&Effect], trigger: Option<ShapeId>) -> String {
        let id = self.id();
        let mut steps = String::new();
        for step in steps_of(effects) {
            steps += &self.step(&step, id, trigger.is_some());
        }
        let Some(ShapeId(shape)) = trigger else {
            let edge = |name: &str, event: &str| {
                format!(
                    "<p:{name}><p:cond evt=\"{event}\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:{name}>"
                )
            };
            return format!(
                "<p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"{id}\" dur=\"indefinite\" nodeType=\"mainSeq\">\
                 <p:childTnLst>{steps}</p:childTnLst></p:cTn>{}{}</p:seq>",
                edge("prevCondLst", "onPrev"),
                edge("nextCondLst", "onNext")
            );
        };
        let click = format!(
            "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"{shape}\"/></p:tgtEl></p:cond>"
        );
        format!(
            "<p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"{id}\" restart=\"whenNotActive\" fill=\"hold\" evtFilter=\"cancelBubble\" nodeType=\"interactiveSeq\">\
             <p:stCondLst>{click}</p:stCondLst><p:endSync evt=\"end\" delay=\"0\"><p:rtn val=\"all\"/></p:endSync>\
             <p:childTnLst>{steps}</p:childTnLst></p:cTn><p:nextCondLst>{click}</p:nextCondLst></p:seq>"
        )
    }

    /// Один щелчок. Эффекты «после предыдущего» начинают новую группу.
    fn step(&mut self, effects: &[&Effect], sequence: u32, is_triggered: bool) -> String {
        let id = self.id();
        // Первый шаг без щелчка начинается вместе со слайдом.
        let auto = match effects.first().map(|effect| effect.start) {
            Some(Start::Click) | None => String::new(),
            // Без щелчка по фигуре её шаги не начинаются.
            Some(_) if is_triggered => String::new(),
            Some(_) => {
                format!("<p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"{sequence}\"/></p:cond>")
            }
        };
        let mut groups = String::new();
        let mut end = 0_u32;
        for group in effects.chunk_by(|_, next| next.start != Start::After) {
            let begin = end;
            let id = self.id();
            let mut content = String::new();
            for effect in group {
                content += &self.effect(effect);
                let length = self.slide.effect_length(effect);
                let length = length.unwrap_or_else(|| effect.duration());
                end = end.max(begin.saturating_add(effect.delay).saturating_add(length));
            }
            let _ = write!(
                groups,
                "<p:par><p:cTn id=\"{id}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"{begin}\"/></p:stCondLst>\
                 <p:childTnLst>{content}</p:childTnLst></p:cTn></p:par>"
            );
        }
        format!(
            "<p:par><p:cTn id=\"{id}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/>{auto}</p:stCondLst>\
             <p:childTnLst>{groups}</p:childTnLst></p:cTn></p:par>"
        )
    }

    /// Эффект файла с теми же действиями.
    fn origin(&self, effect: &Effect) -> Option<(NodeId, &Effect)> {
        let at = effect.origin? as usize;
        let known = self.source.as_ref()?.effects;
        let known = known.iter().find(|known| known.origin == effect.origin)?;
        Some((self.nodes.get(at)?.0, known))
    }

    /// Хватит ли эффекту точечных замен в исходном XML: запуска, времени и
    /// номеров абзацев. Так сохраняется звук.
    fn is_kept(&self, effect: &Effect) -> bool {
        let tree = self.source.as_ref().map(|source| source.tree);
        let (Some(tree), Some((node, known))) = (tree, self.origin(effect)) else {
            return false;
        };
        let is_ranged = |part: Part| matches!(part, Part::Paragraphs(..));
        let part = match is_ranged(effect.part) && is_ranged(known.part) {
            true => known.part,
            false => effect.part,
        };
        let same = Effect {
            start: known.start,
            delay: known.delay,
            trigger: known.trigger,
            part,
            actions: timed_like(&effect.actions, &known.actions),
            ..effect.clone()
        };
        same == *known && retimed(tree, node, known, effect).is_some()
    }

    fn effect(&mut self, effect: &Effect) -> String {
        if self.is_kept(effect)
            && let Some(xml) = self.raw_effect(effect)
        {
            return xml;
        }
        let id = self.id();
        let group = self.group(effect);
        let mut content = String::new();
        for action in &effect.actions {
            content += &self.action(effect, action);
        }
        let class = match effect.class {
            EffectClass::Entrance => "entr",
            EffectClass::Emphasis => "emph",
            EffectClass::Exit => "exit",
            EffectClass::Path => "path",
            EffectClass::Media => "mediacall",
        };
        let letters = effect.letters.map(lettering_xml).unwrap_or_default();
        let after = self.kept_sound(effect, id);
        let group = group.map_or(String::new(), |group| format!(" grpId=\"{group}\""));
        format!(
            "<p:par><p:cTn id=\"{id}\" presetID=\"{}\" presetClass=\"{class}\" presetSubtype=\"{}\" fill=\"hold\"{group} nodeType=\"{}\">\
             <p:stCondLst><p:cond delay=\"{}\"/></p:stCondLst>{letters}<p:childTnLst>{content}</p:childTnLst>{after}</p:cTn></p:par>",
            effect.preset,
            effect.variant,
            node_type(effect.start),
            effect.delay
        )
    }

    /// То, что идёт вместе с эффектом, например звук. Модель его не знает,
    /// поэтому перенастроенный эффект берёт его из файла.
    fn kept_sound(&mut self, effect: &Effect, id: u32) -> String {
        let found = self.origin(effect).map(|(node, _)| node);
        let tree = self.source.as_ref().map(|source| source.tree);
        let (Some(node), Some(tree)) = (found, tree) else {
            return String::new();
        };
        let after = tree.child(node, ns::SLIDE, "subTnLst").and_then(|inner| {
            // Звук начинается вместе с эффектом и ссылается на его номер.
            let known = number(tree, node, "id").map(|old| (old, id));
            self.renumbered(inner, Patch::new(), known)
        });
        after.unwrap_or_default()
    }

    /// Исходный XML эффекта с новыми номерами, запуском и временем.
    fn raw_effect(&mut self, effect: &Effect) -> Option<String> {
        let (node, known) = self.origin(effect)?;
        let (start, wait, part) = (known.start, known.delay, known.part);
        let tree = self.source.as_ref()?.tree;
        let times = retimed(tree, node, known, effect)?;
        let holder = tree.parent(node)?;
        let mut patch = Patch::new();
        if effect.start != start {
            patch.set_attribute(tree, node, "nodeType", Some(node_type(effect.start)));
        }
        if effect.delay != wait {
            set_delay(tree, node, effect.delay, &mut patch)?;
        }
        for (node, time) in times {
            match time {
                Time::Delay(value) => set_delay(tree, node, value, &mut patch)?,
                Time::Length(value) => {
                    patch.set_attribute(tree, node, "dur", Some(&value.to_string()));
                }
            }
        }
        if let (Part::Paragraphs(from, to), true) = (effect.part, effect.part != part) {
            for range in tree.descendants_named(node, ns::SLIDE, "pRg") {
                patch.set_attribute(tree, range, "st", Some(&from.to_string()));
                patch.set_attribute(tree, range, "end", Some(&to.to_string()));
            }
        }
        self.renumbered(holder, patch, None)
    }

    /// XML узла файла с номерами, которых ещё нет на слайде. `outer` — прежний
    /// и новый номер узла, внутри которого он лежит.
    fn renumbered(
        &mut self,
        node: NodeId,
        mut patch: Patch,
        outer: Option<(u32, u32)>,
    ) -> Option<String> {
        let tree = self.source.as_ref()?.tree;
        let mut names: BTreeMap<u32, u32> = outer.into_iter().collect();
        for own in tree.descendants_named(node, ns::SLIDE, "cTn") {
            let fresh = self.id();
            if let Some(id) = number(tree, own, "id") {
                names.insert(id, fresh);
            }
            patch.set_attribute(tree, own, "id", Some(&fresh.to_string()));
        }
        for own in tree.descendants_named(node, ns::SLIDE, "tn") {
            let known = number(tree, own, "val").and_then(|id: u32| names.get(&id));
            if let Some(id) = known {
                patch.set_attribute(tree, own, "val", Some(&id.to_string()));
            }
        }
        patch.apply_within(tree.source(), tree.span(node)).ok()
    }

    /// Номер сборки для фигуры с текстом. По нему PowerPoint отличает эффекты
    /// одной фигуры друг от друга.
    fn group(&mut self, effect: &Effect) -> Option<u32> {
        let shape = self.slide.shape(effect.shape).ok()?;
        if shape.kind != ShapeKind::Figure || shape.text.is_none() {
            return None;
        }
        let known = self.groups.entry(effect.shape).or_default();
        let is_free = |group: &u32| !known.contains(group);
        let by_paragraph = matches!(effect.part, Part::Paragraphs(..));
        // Абзацы одного эффекта составляют одну сборку.
        let group = match effect.group {
            Some(group) => group,
            None => (0..).find(is_free).unwrap_or(0),
        };
        known.insert(group);
        if self.built.insert((effect.shape, group)) {
            let build = build_xml(shape, group, by_paragraph);
            self.builds.push(build);
        }
        Some(group)
    }

    /// Записи о сборке перенесённых эффектов и объектов.
    fn keep_builds(&mut self) {
        let Some(source) = &self.source else {
            return;
        };
        let tree = source.tree;
        let timing = tree.child(tree.root(), ns::SLIDE, "timing");
        let list = timing.and_then(|node| tree.child(node, ns::SLIDE, "bldLst"));
        let mut kept = Vec::new();
        for node in list.into_iter().flat_map(|list| tree.elements(list)) {
            let shape = number(tree, node, "spid").map(ShapeId);
            let group: Option<u32> = number(tree, node, "grpId");
            let (Some(shape), Some(group)) = (shape, group) else {
                continue;
            };
            let is_used = self.slide.effects.iter().any(|effect| {
                effect.shape == shape && effect.group.unwrap_or(0) == group && self.is_kept(effect)
            });
            if is_used && self.slide.shape(shape).is_ok() && self.built.insert((shape, group)) {
                kept.push(tree.raw(node).to_owned());
            }
        }
        kept.append(&mut self.builds);
        self.builds = kept;
    }

    /// Проигрыватели записей: перенесённые из файла и новые.
    fn media(&mut self) -> String {
        let (mut output, known) = self.known_media();
        let slide = self.slide;
        let fresh = slide
            .shapes
            .iter()
            .filter(|shape| !known.contains(&shape.id));
        for shape in fresh {
            let Some(track) = &shape.track else { continue };
            let kind = if track.is_video { "video" } else { "audio" };
            let (id, ShapeId(target)) = (self.id(), shape.id);
            let own = track.playback;
            let mark = match track.is_narration {
                true => " isNarration=\"1\"",
                false => "",
            };
            let shown = match own.hides {
                true => " showWhenStopped=\"0\"",
                false => "",
            };
            let count = match own.loops {
                true => " repeatCount=\"indefinite\"",
                false => "",
            };
            let volume = own.volume;
            let _ = write!(
                output,
                "<p:{kind}{mark}><p:cMediaNode vol=\"{volume}\"{shown}><p:cTn id=\"{id}\"{count} fill=\"hold\" display=\"0\">\
                 <p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst></p:cTn>\
                 <p:tgtEl><p:spTgt spid=\"{target}\"/></p:tgtEl></p:cMediaNode></p:{kind}>"
            );
        }
        output
    }

    /// Проигрыватели из файла и фигуры, к которым они относятся.
    fn known_media(&mut self) -> (String, HashSet<ShapeId>) {
        let mut shapes = HashSet::new();
        let Some(source) = &self.source else {
            return (String::new(), shapes);
        };
        let tree = source.tree;
        let timing = tree.child(tree.root(), ns::SLIDE, "timing");
        let nodes: Vec<NodeId> = timing
            .into_iter()
            .flat_map(|timing| {
                let audio = tree.descendants_named(timing, ns::SLIDE, "audio");
                audio.chain(tree.descendants_named(timing, ns::SLIDE, "video"))
            })
            .filter(|node| {
                // Звук внутри эффекта переносится вместе с эффектом.
                let mut owner = tree.parent(*node);
                while let Some(node) = owner {
                    if tree.attribute(node, "presetClass").is_some() {
                        return false;
                    }
                    owner = tree.parent(node);
                }
                let target = tree.descendants_named(*node, ns::SLIDE, "spTgt").next();
                let shape = target.and_then(|node| number(tree, node, "spid"));
                shapes.extend(shape.map(ShapeId));
                shape.is_none_or(|shape| self.slide.shape(ShapeId(shape)).is_ok())
            })
            .collect();
        let mut output = String::new();
        for node in nodes {
            output += &self
                .renumbered(node, Patch::new(), None)
                .unwrap_or_default();
        }
        (output, shapes)
    }

    fn action(&mut self, effect: &Effect, action: &Action) -> String {
        let id = self.id();
        let time = |value: u32| match value {
            FOREVER => "indefinite".to_owned(),
            value => value.to_string(),
        };
        let mut own = format!("<p:cTn id=\"{id}\" dur=\"{}\"", time(action.duration));
        if action.repeat != 1000 {
            let _ = write!(own, " repeatCount=\"{}\"", time(action.repeat));
        }
        if action.accelerate > 0 {
            let _ = write!(own, " accel=\"{}\"", action.accelerate);
        }
        if action.decelerate > 0 {
            let _ = write!(own, " decel=\"{}\"", action.decelerate);
        }
        if action.reverses {
            own += " autoRev=\"1\"";
        }
        if action.holds {
            own += " fill=\"hold\"";
        }
        if !action.pace.is_empty() {
            let points = action
                .pace
                .iter()
                .map(|(at, value)| format!("{at}, {value}"));
            let _ = write!(
                own,
                " tmFilter=\"{}\"",
                points.collect::<Vec<_>>().join("; ")
            );
        }
        let _ = write!(
            own,
            "><p:stCondLst><p:cond delay=\"{}\"/></p:stCondLst></p:cTn>",
            action.begin
        );
        let ShapeId(shape) = effect.shape;
        let target = match effect.part {
            Part::Whole => format!("<p:spTgt spid=\"{shape}\"/>"),
            Part::Background => format!("<p:spTgt spid=\"{shape}\"><p:bg/></p:spTgt>"),
            Part::Paragraphs(from, to) => format!(
                "<p:spTgt spid=\"{shape}\"><p:txEl><p:pRg st=\"{from}\" end=\"{to}\"/></p:txEl></p:spTgt>"
            ),
        };
        let behavior = |more: &str, names: &[&str]| {
            let names: String = names
                .iter()
                .map(|name| format!("<p:attrName>{}</p:attrName>", escape_text(name)))
                .collect();
            let names = match names.is_empty() {
                true => names,
                false => format!("<p:attrNameLst>{names}</p:attrNameLst>"),
            };
            format!("<p:cBhvr{more}>{own}<p:tgtEl>{target}</p:tgtEl>{names}</p:cBhvr>")
        };
        change_xml(&action.change, &behavior)
    }
}

/// Новое значение времени в узле файла.
#[derive(Clone, Copy, PartialEq)]
enum Time {
    Delay(u32),
    Length(u32),
}

fn set_delay(tree: &XmlTree, node: NodeId, value: u32, patch: &mut Patch) -> Option<()> {
    let list = tree.child(node, ns::SLIDE, "stCondLst")?;
    let first = tree.child(list, ns::SLIDE, "cond")?;
    patch.set_attribute(tree, first, "delay", Some(&value.to_string()));
    Some(())
}

/// Действия с временем из `known`: остальное должно совпасть.
fn timed_like(own: &[Action], known: &[Action]) -> Vec<Action> {
    let mut known = known.iter();
    let own = own.iter().map(|action| match known.next() {
        Some(known) => Action {
            begin: known.begin,
            duration: known.duration,
            ..action.clone()
        },
        None => action.clone(),
    });
    own.collect()
}

/// Замены, которые дают действиям эффекта новое время. `None` — точечно его не
/// записать.
fn retimed(
    tree: &XmlTree,
    node: NodeId,
    known: &Effect,
    effect: &Effect,
) -> Option<Vec<(NodeId, Time)>> {
    let mut output: Vec<(NodeId, Time)> = Vec::new();
    let mut pairs = effect.actions.iter().zip(&known.actions);
    if pairs.all(|(new, old)| (new.begin, new.duration) == (old.begin, old.duration)) {
        return Some(output);
    }
    let places = action_places(tree, node);
    if places.len() != effect.actions.len() {
        return None;
    }
    let scale = f64::from(effect.duration()) / f64::from(known.duration().max(1));
    // Одно значение на узел: действия одного узла меняются вместе.
    let mut set = |node: NodeId, time: Time| {
        let is_other = |(own, known): &&(NodeId, Time)| {
            let is_same_kind = std::mem::discriminant(known) == std::mem::discriminant(&time);
            *own == node && is_same_kind
        };
        match output.iter().find(is_other) {
            Some((_, known)) => (*known == time).then_some(()),
            None => {
                output.push((node, time));
                Some(())
            }
        }
    };
    for (action, place) in effect.actions.iter().zip(&places) {
        let mut before = 0_u32;
        for group in &place.groups {
            let wait = (f64::from(delay(tree, *group)) * scale) as u32;
            before = before.checked_add(wait)?;
            set(*group, Time::Delay(wait))?;
        }
        set(place.time, Time::Delay(action.begin.checked_sub(before)?))?;
        set(place.time, Time::Length(action.duration))?;
    }
    // Неизменное не переписывается: `indefinite` остаётся словом.
    output.retain(|(node, time)| match time {
        Time::Delay(value) => delay(tree, *node) != *value,
        Time::Length(value) => {
            number(tree, *node, "dur").unwrap_or(match value {
                &FOREVER => FOREVER,
                _ => 1,
            }) != *value
        }
    });
    let has_place = |node: NodeId| {
        let list = tree.child(node, ns::SLIDE, "stCondLst");
        list.is_some_and(|list| tree.child(list, ns::SLIDE, "cond").is_some())
    };
    let mut delays = output.iter();
    let is_written = delays.all(|(node, time)| !matches!(time, Time::Delay(_)) || has_place(*node));
    is_written.then_some(output)
}

fn change_xml(change: &Change, behavior: &dyn Fn(&str, &[&str]) -> String) -> String {
    match change {
        Change::Set { attribute, value } => format!(
            "<p:set>{}<p:to>{}</p:to></p:set>",
            behavior("", &[attribute]),
            value_xml(value)
        ),
        Change::Animate { attribute, keys } => {
            let keys: String = keys
                .iter()
                .map(|key| {
                    let formula = key.formula.as_ref().map(|text| escape_attribute(text));
                    let formula = formula.map_or(String::new(), |text| format!(" fmla=\"{text}\""));
                    let value = value_xml(&key.value);
                    format!(
                        "<p:tav tm=\"{}\"{formula}><p:val>{value}</p:val></p:tav>",
                        key.at
                    )
                })
                .collect();
            let own = behavior(" additive=\"base\"", &[attribute]);
            format!(
                "<p:anim calcmode=\"lin\" valueType=\"num\">{own}<p:tavLst>{keys}</p:tavLst></p:anim>"
            )
        }
        Change::Filter { name, is_out } => {
            let way = if *is_out { "out" } else { "in" };
            let name = escape_attribute(name);
            let own = behavior("", &[]);
            format!("<p:animEffect transition=\"{way}\" filter=\"{name}\">{own}</p:animEffect>")
        }
        Change::Move { path } => format!(
            "<p:animMotion origin=\"layout\" path=\"{}\" pathEditMode=\"relative\">{}</p:animMotion>",
            escape_attribute(path),
            behavior("", &["ppt_x", "ppt_y"])
        ),
        Change::Scale { from, to } => {
            let own = behavior("", &[]);
            let ends = match *from == (100_000, 100_000) {
                true => format!("<p:by x=\"{}\" y=\"{}\"/>", to.0, to.1),
                false => format!(
                    "<p:from x=\"{}\" y=\"{}\"/><p:to x=\"{}\" y=\"{}\"/>",
                    from.0, from.1, to.0, to.1
                ),
            };
            format!("<p:animScale>{own}{ends}</p:animScale>")
        }
        Change::Turn { from, to } => {
            let own = behavior("", &["r"]);
            let ends = match from {
                0 => format!("by=\"{to}\""),
                from => format!("from=\"{from}\" to=\"{to}\""),
            };
            format!("<p:animRot {ends}>{own}</p:animRot>")
        }
        Change::Tint { attribute, to } => format!(
            "<p:animClr clrSpc=\"rgb\" dir=\"cw\">{}<p:to>{}</p:to></p:animClr>",
            behavior("", &[attribute]),
            color_xml(to, "a:")
        ),
        Change::Command { name } => format!(
            "<p:cmd type=\"call\" cmd=\"{}\">{}</p:cmd>",
            escape_attribute(name),
            behavior("", &[])
        ),
    }
}

fn value_xml(value: &Value) -> String {
    match value {
        Value::Number(number) => format!("<p:fltVal val=\"{number}\"/>"),
        Value::Text(text) => format!("<p:strVal val=\"{}\"/>", escape_attribute(text)),
        Value::Flag(flag) => format!("<p:boolVal val=\"{}\"/>", u8::from(*flag)),
        Value::Color(color) => format!("<p:clrVal>{}</p:clrVal>", color_xml(color, "a:")),
    }
}

fn lettering_xml(letters: Lettering) -> String {
    let unit = match letters.unit {
        TextUnit::Word => "wd",
        TextUnit::Letter => "lt",
    };
    let back = if letters.is_backward {
        " backwards=\"1\""
    } else {
        ""
    };
    let gap = match letters.gap {
        Gap::Share(share) => format!("<p:tmPct val=\"{share}\"/>"),
        Gap::Time(time) => format!("<p:tmAbs val=\"{time}\"/>"),
    };
    format!("<p:iterate type=\"{unit}\"{back}>{gap}</p:iterate>")
}

fn node_type(start: Start) -> &'static str {
    match start {
        Start::Click => "clickEffect",
        Start::With => "withEffect",
        Start::After => "afterEffect",
    }
}

/// Делит эффекты по щелчкам.
fn steps_of<'a>(effects: &[&'a Effect]) -> Vec<Vec<&'a Effect>> {
    let steps = effects.chunk_by(|_, next| next.start != Start::Click);
    steps.map(<[&Effect]>::to_vec).collect()
}

fn build_xml(shape: &Shape, group: u32, by_paragraph: bool) -> String {
    let ShapeId(id) = shape.id;
    let more = match (by_paragraph, shape.look.is_empty()) {
        (true, _) => " build=\"p\"",
        (false, false) => " animBg=\"1\"",
        (false, true) => "",
    };
    format!("<p:bldP spid=\"{id}\" grpId=\"{group}\"{more}/>")
}
