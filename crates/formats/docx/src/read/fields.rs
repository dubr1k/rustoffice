//! Поля: участки с кодом и готовым значением.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{Field, FieldPart, InlineObject, ObjectKind, PageNumber};

use super::attribute;
use super::inline::is_text;

/// Граница поля, которое занимает несколько абзацев.
pub(super) struct Edge {
    /// Последний узел границы: у начала это участок с разделителем.
    pub last: NodeId,
    pub part: FieldPart,
    pub code: String,
}

/// Границы полей из нескольких абзацев по первому узлу. Поле попадает сюда,
/// только если его начало и конец стоят в отдельных участках без текста:
/// остальные читаются обычным текстом.
pub(super) fn edges(tree: &XmlTree) -> HashMap<NodeId, Edge> {
    let mut output = HashMap::new();
    // Начала незавершённых полей.
    let mut open: Vec<NodeId> = Vec::new();
    for node in tree.descendants(tree.root()) {
        if !tree.is(node, ns::WORD, "fldChar") {
            continue;
        }
        let Some(run) = tree.parent(node) else {
            continue;
        };
        match attribute(tree, node, "fldCharType").as_deref() {
            Some("begin") => open.push(run),
            Some("end") => {
                let Some(begin) = open.pop() else { continue };
                if paragraph(tree, begin) == paragraph(tree, run)
                    || !is_bare(tree, run, &["fldChar"])
                {
                    continue;
                }
                let Some((last, code)) = opening(tree, begin) else {
                    continue;
                };
                let edge = |last, part, code| Edge { last, part, code };
                output.insert(begin, edge(last, FieldPart::Open, code));
                output.insert(run, edge(run, FieldPart::Close, String::new()));
            }
            _ => {}
        }
    }
    output
}

fn paragraph(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let mut node = tree.parent(node)?;
    while !tree.is(node, ns::WORD, "p") {
        node = tree.parent(node)?;
    }
    Some(node)
}

/// В участке нет ничего, кроме свойств и названных элементов.
fn is_bare(tree: &XmlTree, run: NodeId, names: &[&str]) -> bool {
    tree.is(run, ns::WORD, "r")
        && tree.elements(run).all(|child| {
            let mut known = names.iter().chain(&["rPr"]);
            known.any(|name| tree.is(child, ns::WORD, name))
                && tree.elements(child).next().is_none()
                || tree.is(child, ns::WORD, "rPr")
        })
}

/// Последний участок начала поля и код. Участки идут подряд и кончаются
/// разделителем.
fn opening(tree: &XmlTree, begin: NodeId) -> Option<(NodeId, String)> {
    let siblings: Vec<NodeId> = tree
        .elements(tree.parent(begin)?)
        .skip_while(|node| *node != begin)
        .take_while(|node| is_bare(tree, *node, &["fldChar", "instrText"]))
        .collect();
    let marks = siblings.iter().enumerate().flat_map(|(at, node)| {
        let marks: Vec<String> = field_marks(tree, *node).collect();
        marks.into_iter().map(move |mark| (at, mark))
    });
    let marks: Vec<(usize, String)> = marks.take(2).collect();
    let [(0, first), (last, second)] = marks.as_slice() else {
        return None;
    };
    if first != "begin" || second != "separate" {
        return None;
    }
    let code = field_code(tree, &siblings[..=*last]);
    Some((siblings[*last], code.trim().to_owned()))
}

/// Учитываем коды даже внутри непрозрачных объектов и вложенных полей.
/// Word может разбить одно имя поля на несколько участков.
pub(super) fn citations(tree: &XmlTree, roots: &[NodeId]) -> Vec<String> {
    let mut result = Vec::new();
    let mut stack: Vec<Option<String>> = Vec::new();
    let mut take = |raw: String| {
        if raw
            .split_whitespace()
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("CITATION"))
        {
            result.push(raw);
        }
    };
    for node in roots
        .iter()
        .flat_map(|&node| std::iter::once(node).chain(tree.descendants(node)))
    {
        if tree.namespace(node) != ns::WORD {
            continue;
        }
        match tree.local_name(node) {
            "fldSimple" => {
                if let Some(code) = attribute(tree, node, "instr") {
                    take(code);
                }
            }
            "fldChar" => match attribute(tree, node, "fldCharType").as_deref() {
                Some("begin") => stack.push(Some(String::new())),
                Some("separate") => {
                    if let Some(code) = stack.last_mut().and_then(Option::take) {
                        take(code);
                    }
                }
                Some("end") => {
                    if let Some(Some(code)) = stack.pop() {
                        take(code);
                    }
                }
                _ => {}
            },
            "instrText" => {
                if let Some(Some(code)) = stack.last_mut() {
                    code.push_str(&tree.text(node));
                }
            }
            _ => {}
        }
    }
    for raw in stack.into_iter().flatten() {
        take(raw);
    }
    result
}

/// Объект поля, которое стоит в строке целиком.
pub(super) fn object(tree: &XmlTree, nodes: &[NodeId], code: &str, label: String) -> InlineObject {
    let number = page_number(code);
    let is_known = number.is_none() && !code.trim().is_empty() && is_plain(tree, nodes);
    let protected_citations = if is_known {
        Vec::new()
    } else {
        citations(tree, nodes)
    };
    InlineObject {
        number,
        protected_citations,
        field: is_known.then(|| Field::whole(code.trim())),
        ..InlineObject::new(ObjectKind::Field, label)
    }
}

/// Состоит ли поле только из кода и текста. Вложенное поле, элемент формы и
/// рисунок при пересчёте пропали бы.
fn is_plain(tree: &XmlTree, nodes: &[NodeId]) -> bool {
    const KNOWN: [&str; 9] = [
        "r",
        "t",
        "delText",
        "instrText",
        "delInstrText",
        "fldChar",
        "rPr",
        "proofErr",
        "fldSimple",
    ];
    let mut starts = 0;
    let mut stack: Vec<NodeId> = nodes.to_vec();
    while let Some(node) = stack.pop() {
        let mut known = KNOWN.iter();
        if !known.any(|name| tree.is(node, ns::WORD, name)) {
            return false;
        }
        let name = tree.local_name(node);
        if matches!(name, "fldSimple" | "fldChar") && attribute(tree, node, "fldLock").is_some() {
            return false;
        }
        starts += usize::from(name == "fldSimple");
        if name == "fldChar" {
            let is_begin = attribute(tree, node, "fldCharType").as_deref() == Some("begin");
            starts += usize::from(is_begin);
        }
        if name != "rPr" {
            stack.extend(tree.elements(node));
        }
    }
    starts == 1
}

/// Сколько соседних узлов занимает поле, начавшееся в первом из них.
/// У поля, которое заканчивается в другом абзаце, это ноль.
pub(super) fn complete_field(tree: &XmlTree, nodes: &[NodeId]) -> usize {
    let Some(first) = nodes.first() else { return 0 };
    let starts = field_marks(tree, *first).any(|mark| mark == "begin");
    if !starts {
        return 0;
    }
    let mut depth = 0;
    for (index, node) in nodes.iter().enumerate() {
        let marks: Vec<String> = if tree.is(*node, ns::WORD, "r") {
            field_marks(tree, *node).collect()
        } else {
            let runs = tree.descendants_named(*node, ns::WORD, "r");
            runs.flat_map(|run| field_marks(tree, run).collect::<Vec<_>>())
                .collect()
        };
        for mark in marks {
            match mark.as_str() {
                "begin" => depth += 1,
                "end" => depth -= 1,
                _ => {}
            }
        }
        if depth <= 0 {
            return index + 1;
        }
    }
    0
}

fn field_marks(tree: &XmlTree, run: NodeId) -> impl Iterator<Item = String> + '_ {
    tree.children_named(run, ns::WORD, "fldChar")
        .filter_map(|node| attribute(tree, node, "fldCharType"))
}

/// Номер страницы или их число. Поле с особым видом номера остаётся обычным.
pub(super) fn page_number(code: &str) -> Option<PageNumber> {
    let mut words = code.split_whitespace();
    let name = words.next()?;
    let number = match name.to_ascii_uppercase().as_str() {
        "PAGE" => PageNumber::Page,
        "NUMPAGES" => PageNumber::Pages,
        _ => return None,
    };
    let is_plain = |word: &str| {
        let word = word.trim_start_matches("\\*").to_ascii_lowercase();
        matches!(&*word, "" | "mergeformat" | "arabic")
    };
    words.all(is_plain).then_some(number)
}

/// Код поля до разделителя верхнего уровня.
pub(super) fn field_code(tree: &XmlTree, nodes: &[NodeId]) -> String {
    let mut output = String::new();
    let all = nodes
        .iter()
        .flat_map(|node| std::iter::once(*node).chain(tree.descendants(*node)));
    let mut depth = 0;
    for node in all {
        if tree.is(node, ns::WORD, "fldChar") {
            match attribute(tree, node, "fldCharType").as_deref() {
                Some("begin") => depth += 1,
                Some("separate") if depth == 1 => break,
                Some("end") => depth -= 1,
                _ => {}
            }
        } else if ["instrText", "delInstrText"]
            .iter()
            .any(|name| tree.is(node, ns::WORD, name))
        {
            output.push_str(&tree.text(node));
        }
    }
    output
}

/// Видимый результат поля: текст после разделителя верхнего уровня.
pub(super) fn field_result(tree: &XmlTree, nodes: &[NodeId]) -> String {
    let mut output = String::new();
    let mut depth = 0;
    let mut shown = false;
    for node in nodes
        .iter()
        .flat_map(|node| std::iter::once(*node).chain(tree.descendants(*node)))
    {
        if tree.is(node, ns::WORD, "fldChar") {
            match attribute(tree, node, "fldCharType").as_deref() {
                Some("begin") => depth += 1,
                Some("separate") if depth == 1 => shown = true,
                Some("end") => depth -= 1,
                _ => {}
            }
        } else if is_text(tree, node) && shown {
            output.push_str(&tree.text(node));
        }
    }
    output
}
