//! Схема состояний. Показывается как блок-схема.

use super::flow::{Draft, direction};
use super::label::clean;
use crate::{End, Flow, Link, NodeShape, Stroke};

pub fn parse(lines: &[String]) -> Option<Flow> {
    let mut draft = Draft::default();
    for line in lines {
        let word = line.split_whitespace().next()?;
        match word {
            "}" => draft.open.pop().map(|_| ())?,
            "direction" => {
                let side = direction(line[word.len()..].trim())?;
                // Направление внутри состояния на всю схему не влияет.
                if draft.open.is_empty() {
                    draft.flow.direction = side;
                }
            }
            // Заметки и параллельные части не рисуются, а схема без них врёт.
            "note" | "--" => return None,
            "classDef" | "class" | "style" | "hide" | "scale" | "accTitle:" | "accDescr:" => {}
            "state" => state(&mut draft, line[word.len()..].trim())?,
            _ => transition(&mut draft, line)?,
        }
    }
    draft.finish()
}

/// `state "Описание" as s1`, `state s1 {`, `state s1 <<choice>>`.
fn state(draft: &mut Draft, rest: &str) -> Option<()> {
    let (rest, is_open) = match rest.strip_suffix('{') {
        Some(rest) => (rest.trim(), true),
        None => (rest, false),
    };
    let (id, title) = match rest.strip_prefix('"') {
        Some(text) => {
            let (title, rest) = text.split_once('"')?;
            (rest.trim().strip_prefix("as")?.trim(), clean(title))
        }
        None => (rest, clean(rest)),
    };
    if is_open {
        draft.open(id.to_owned(), title);
        return Some(());
    }
    if let Some((id, kind)) = id.split_once("<<") {
        let shape = match kind.trim_end_matches(">>").trim() {
            "choice" => NodeShape::Diamond,
            "fork" | "join" => NodeShape::Bar,
            _ => return None,
        };
        draft.node(id.trim(), Some((String::new(), shape)));
        return Some(());
    }
    draft.node(id, Some((title, NodeShape::Round)));
    Some(())
}

fn transition(draft: &mut Draft, line: &str) -> Option<()> {
    let Some((from, rest)) = line.split_once("-->") else {
        // `s1 : описание` или одно имя.
        let (id, title) = line.split_once(':').unwrap_or((line, line));
        draft.node(plain(id)?, Some((clean(title), NodeShape::Round)));
        return Some(());
    };
    let (to, label) = rest.split_once(':').unwrap_or((rest, ""));
    let from = side(draft, from, true)?;
    let to = side(draft, to, false)?;
    draft.flow.links.push(Link {
        from,
        to,
        label: clean(label),
        stroke: Stroke::Solid,
        tail: End::None,
        head: End::Arrow,
        length: 1,
    });
    Some(())
}

/// Конец перехода. `[*]` слева — начало, справа — конец, своё у каждой группы.
fn side(draft: &mut Draft, text: &str, is_from: bool) -> Option<usize> {
    if text.trim() == "[*]" {
        let group = draft.open.last().copied();
        let shape = if is_from {
            NodeShape::Start
        } else {
            NodeShape::Finish
        };
        let id = format!("[*] {shape:?} {group:?}");
        return Some(draft.node(&id, Some((String::new(), shape))));
    }
    let id = plain(text)?;
    let known = draft.flow.nodes.iter().any(|node| node.id == id);
    let look = (!known).then(|| (id.to_owned(), NodeShape::Round));
    Some(draft.node(id, look))
}

/// Имя состояния без класса оформления.
fn plain(text: &str) -> Option<&str> {
    let id = text.split(":::").next()?.trim();
    let is_plain = !id.is_empty() && !id.contains(['<', '>', '{', '}', '[', ']']);
    is_plain.then_some(id)
}
