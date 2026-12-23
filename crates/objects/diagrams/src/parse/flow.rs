//! Блок-схема: `graph` и `flowchart`.

use std::collections::HashMap;

use super::MAX_PARTS;
use super::label::clean;
use super::scan::Scan;
use crate::{Direction, Flow, Group, Link, Node, NodeShape};

/// Оформление и ссылки. На смысл схемы они не влияют, ссылки не открываются.
const IGNORED: [&str; 9] = [
    "classDef",
    "class",
    "style",
    "linkStyle",
    "click",
    "accTitle",
    "accTitle:",
    "accDescr",
    "accDescr:",
];

/// Схема, которая собирается по строкам.
#[derive(Default)]
pub struct Draft {
    pub flow: Flow,
    known: HashMap<String, usize>,
    /// Открытые группы.
    pub open: Vec<usize>,
}

impl Draft {
    /// Номер узла. Подпись и форма заменяют прежние, если указаны.
    pub fn node(&mut self, id: &str, look: Option<(String, NodeShape)>) -> usize {
        let group = self.open.last().copied();
        let at = *self.known.entry(id.to_owned()).or_insert_with(|| {
            self.flow.nodes.push(Node {
                id: id.to_owned(),
                label: id.to_owned(),
                shape: NodeShape::default(),
                group: None,
            });
            self.flow.nodes.len() - 1
        });
        let node = &mut self.flow.nodes[at];
        // Группа узла — та, где он назван впервые внутри группы.
        node.group = node.group.or(group);
        if let Some((label, shape)) = look {
            (node.label, node.shape) = (label, shape);
        }
        at
    }

    pub fn open(&mut self, id: String, title: String) {
        let parent = self.open.last().copied();
        self.flow.groups.push(Group { id, title, parent });
        self.open.push(self.flow.groups.len() - 1);
    }

    /// Связь с группой ведёт к её первому узлу, сама группа узлом не является.
    pub fn finish(mut self) -> Option<Flow> {
        if !self.open.is_empty() {
            return None;
        }
        let mut place: Vec<usize> = (0..self.flow.nodes.len()).collect();
        let mut is_kept = vec![true; self.flow.nodes.len()];
        for (at, node) in self.flow.nodes.iter().enumerate() {
            let group = self.flow.groups.iter().position(|own| own.id == node.id);
            let inner = group.and_then(|group| {
                let mut nodes = self.flow.nodes.iter();
                nodes.position(|other| {
                    let is_group = self.flow.groups.iter().any(|own| own.id == other.id);
                    !is_group && self.is_inside(other.group, group)
                })
            });
            if let Some(inner) = inner {
                (place[at], is_kept[at]) = (inner, false);
            }
        }
        let mut count = 0;
        let moved: Vec<usize> = is_kept
            .iter()
            .map(|kept| {
                count += usize::from(*kept);
                count.saturating_sub(1)
            })
            .collect();
        for link in &mut self.flow.links {
            link.from = moved[place[link.from]];
            link.to = moved[place[link.to]];
        }
        let mut kept = is_kept.iter();
        self.flow.nodes.retain(|_| *kept.next().unwrap_or(&true));
        let parts = self.flow.nodes.len().max(self.flow.links.len());
        (!self.flow.nodes.is_empty() && parts <= MAX_PARTS).then_some(self.flow)
    }

    fn is_inside(&self, mut group: Option<usize>, wanted: usize) -> bool {
        while let Some(own) = group {
            if own == wanted {
                return true;
            }
            group = self.flow.groups[own].parent;
        }
        false
    }
}

pub fn direction(name: &str) -> Option<Direction> {
    Some(match name.trim_end_matches(';') {
        "TB" | "TD" | "v" => Direction::Down,
        "BT" | "^" => Direction::Up,
        "LR" | ">" => Direction::Right,
        "RL" | "<" => Direction::Left,
        _ => return None,
    })
}

pub fn parse(side: Option<&str>, lines: &[String]) -> Option<Flow> {
    let mut draft = Draft::default();
    if let Some(side) = side {
        draft.flow.direction = direction(side)?;
    }
    let mut is_described = false;
    for line in lines {
        // Описание для чтения с экрана занимает несколько строк в скобках.
        if is_described {
            is_described = !line.contains('}');
            continue;
        }
        if line.starts_with("accDescr") && line.contains('{') {
            is_described = !line.contains('}');
            continue;
        }
        for part in parts(line) {
            statement(&mut draft, part)?;
        }
    }
    draft.finish()
}

/// Части строки, разделённые точкой с запятой вне кавычек и кодов символов.
fn parts(line: &str) -> Vec<&str> {
    let mut output = Vec::new();
    let (mut start, mut is_quoted, mut depth) = (0, false, 0_i32);
    for (at, symbol) in line.char_indices() {
        match symbol {
            '"' => is_quoted = !is_quoted,
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth -= 1,
            ';' if !is_quoted && depth <= 0 => {
                output.push(&line[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    output.push(&line[start..]);
    output.retain(|part| !part.trim().is_empty());
    output
}

fn statement(draft: &mut Draft, line: &str) -> Option<()> {
    let line = line.trim();
    let word = line.split_whitespace().next()?;
    match word {
        "end" => return draft.open.pop().map(|_| ()),
        "direction" => return Some(()),
        "subgraph" => {
            subgraph(draft, line[word.len()..].trim());
            return Some(());
        }
        _ if IGNORED.contains(&word) => return Some(()),
        _ => {}
    }
    let mut scan = Scan::new(line);
    let mut from = nodes(draft, &mut scan)?;
    loop {
        scan.space();
        if scan.is_empty() {
            return Some(());
        }
        let arrow = scan.arrow()?;
        let to = nodes(draft, &mut scan)?;
        for (from, to) in from
            .iter()
            .flat_map(|from| to.iter().map(move |to| (*from, *to)))
        {
            draft.flow.links.push(Link {
                from,
                to,
                label: arrow.label.clone(),
                stroke: arrow.stroke,
                tail: arrow.tail,
                head: arrow.head,
                length: arrow.length,
            });
            // Знак `&` перемножает узлы: предел проверяется сразу.
            if draft.flow.links.len() > MAX_PARTS {
                return None;
            }
        }
        from = to;
    }
}

/// Узлы через `&`.
fn nodes(draft: &mut Draft, scan: &mut Scan<'_>) -> Option<Vec<usize>> {
    let mut output = Vec::new();
    loop {
        scan.space();
        let id = scan.name()?;
        let look = match scan.rest.starts_with("@{") {
            true => described(id, scan)?,
            false => scan.shape()?,
        };
        output.push(draft.node(id, look));
        if scan.skip(":::") {
            scan.name()?;
        }
        scan.space();
        if !scan.skip("&") {
            return Some(output);
        }
    }
}

/// Новая запись узла: `A@{ shape: diamond, label: "Готово?" }`.
#[expect(clippy::option_option, reason = "ошибка отличается от отсутствия")]
fn described(id: &str, scan: &mut Scan<'_>) -> Option<Option<(String, NodeShape)>> {
    let end = scan.rest.find('}')?;
    let inner = &scan.rest[2..end];
    let mut look = (id.to_owned(), NodeShape::Box);
    for pair in inner
        .split([',', '\n'])
        .filter(|pair| !pair.trim().is_empty())
    {
        let (name, value) = pair.split_once(':')?;
        match name.trim() {
            "label" => look.0 = clean(value),
            "shape" => look.1 = named(value.trim())?,
            _ => {}
        }
    }
    scan.rest = &scan.rest[end + 1..];
    Some(Some(look))
}

fn named(shape: &str) -> Option<NodeShape> {
    Some(match shape {
        "rect" | "proc" | "process" | "rectangle" => NodeShape::Box,
        "rounded" | "event" => NodeShape::Round,
        "stadium" | "pill" | "terminal" => NodeShape::Stadium,
        "fr-rect" | "subproc" | "subprocess" | "subroutine" => NodeShape::Subroutine,
        "cyl" | "cylinder" | "database" | "db" => NodeShape::Cylinder,
        "circle" | "circ" => NodeShape::Circle,
        "dbl-circ" | "double-circle" => NodeShape::DoubleCircle,
        "diam" | "diamond" | "decision" | "question" => NodeShape::Diamond,
        "hex" | "hexagon" | "prepare" => NodeShape::Hexagon,
        "lean-r" | "lean-right" | "in-out" => NodeShape::Parallelogram,
        "lean-l" | "lean-left" | "out-in" => NodeShape::ParallelogramBack,
        "trap-b" | "trapezoid" | "trapezoid-bottom" | "priority" => NodeShape::Trapezoid,
        "trap-t" | "trapezoid-top" | "inv-trapezoid" | "manual" => NodeShape::TrapezoidBack,
        _ => return None,
    })
}

fn subgraph(draft: &mut Draft, rest: &str) {
    let mut scan = Scan::new(rest);
    let id = scan.name();
    let title = match id {
        Some(_) if scan.rest.trim_start().starts_with('[') => {
            scan.space();
            scan.shape().flatten().map(|(title, _)| title)
        }
        _ => None,
    };
    // Без скобок вся строка — и имя, и заголовок.
    match (id, title) {
        (Some(id), Some(title)) => draft.open(id.to_owned(), title),
        _ => draft.open(rest.to_owned(), clean(rest)),
    }
}
