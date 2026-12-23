//! Запись элементов управления. Текст к этому времени уже записан, поэтому
//! остаётся поставить новые элементы, снять лишние и поменять настройки.

use std::collections::HashMap;
use std::ops::Range;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::{Package, ns};
use ro_writer::{Binding, Control, ControlKind, Document};

use super::settings::Writer;
use super::{Controls, binding};
use crate::DocxError;
use crate::read::{self, Opened, attribute};
use crate::source::{Source, SourceParagraph};

/// Элемент на своём месте. Номер из модели сюда не попадает.
#[derive(Debug, Clone, PartialEq)]
struct Placed {
    paragraph: usize,
    range: Range<usize>,
    control: Control,
    is_empty: bool,
}

/// Элементы документа вместе с номерами в модели.
fn numbered(document: &Document) -> Vec<(u32, String, Placed)> {
    let all = document.controls();
    if all.is_empty() {
        return Vec::new();
    }
    let paragraphs = document.paragraphs().iter().enumerate();
    let order: HashMap<_, _> = paragraphs.map(|(at, own)| (own.id, at)).collect();
    let all = all.into_iter().filter_map(|own| {
        let is_empty = own.is_empty();
        let control = Control {
            id: 0,
            // В файле подсказка — это текст незаполненного элемента.
            prompt: is_empty.then(|| own.text.clone()),
            ..(*own.control).clone()
        };
        let placed = Placed {
            paragraph: *order.get(&own.paragraph)?,
            range: own.range,
            control,
            is_empty,
        };
        Some((own.control.id, own.text, placed))
    });
    all.collect()
}

/// Настройки без связи с данными: копия элемента её не получает.
fn unbound(control: &Control) -> Control {
    Control {
        binding: Binding::None,
        ..control.clone()
    }
}

pub(crate) fn is_same(a: &Document, b: &Document) -> bool {
    let (a, b) = (numbered(a), numbered(b));
    let same = |(a, b): (&(u32, String, Placed), &(u32, String, Placed))| {
        let is_here = a.2.paragraph == b.2.paragraph && a.2.range == b.2.range;
        is_here && unbound(&a.2.control) == unbound(&b.2.control)
    };
    a.len() == b.len() && a.iter().zip(&b).all(same)
}

fn unsupported() -> DocxError {
    DocxError::Unsupported(Phrase::new(
        "элемент управления, который охватывает часть ссылки или исправления",
        "a control that covers a part of a link or a tracked change",
    ))
}

/// Приводит элементы файла к документу.
pub(crate) fn place(
    package: &mut Package,
    main: &str,
    document: &Document,
    before: &Source,
) -> Result<(), DocxError> {
    let wanted = numbered(document);
    let was = texts(&before.paragraphs);
    if wanted.is_empty() && was.is_empty() {
        return Ok(());
    }
    let Opened {
        document: written,
        source,
        ..
    } = read::read(package, main)?;
    let actual = numbered(&written);
    let tree = &source.tree;
    let known = Controls::read(tree);
    let node = |id: u32| known.items.get(id as usize).map(|own| own.node);
    let writer = Writer {
        tree,
        prefix: tree.prefix(tree.root()),
        language: document.surroundings.language,
    };
    let mut patch = Patch::new();
    let mut left: Vec<&(u32, String, Placed)> = actual.iter().collect();
    let mut added: Vec<&Placed> = Vec::new();
    let mut bound: Vec<(NodeId, String)> = Vec::new();
    for (id, text, own) in &wanted {
        let is_here = |other: &Placed| other.paragraph == own.paragraph && other.range == own.range;
        let Some(at) = left.iter().position(|(_, _, other)| is_here(other)) else {
            added.push(own);
            continue;
        };
        let (number, _, other) = left.remove(at);
        let Some(node) = node(*number) else { continue };
        if unbound(&own.control) != unbound(&other.control) {
            let xml = writer.write(Some(node), &own.control, own.is_empty, None);
            match tree.child(node, ns::WORD, "sdtPr") {
                Some(old) => patch.replace(tree.span(old), xml),
                None => patch.insert(tree.open_tag(node).end, xml),
            }
        }
        let is_changed = was.get(id).is_none_or(|old| old != text);
        if own.control.binding == Binding::Data && is_changed {
            bound.push((node, value(own, text)));
        }
    }
    let loose: Vec<NodeId> = left.iter().filter_map(|(id, ..)| node(*id)).collect();
    for node in &loose {
        unwrap(tree, *node, &mut patch);
    }
    let mut ids = Ids::new(tree);
    for own in added {
        let (start, end) = edges(&source, own, &loose)?;
        // Сдвинувшийся элемент сохраняет незнакомые настройки.
        let near = left.iter().find(|(_, _, other)| {
            let is_over = other.range.start < own.range.end && own.range.start < other.range.end;
            other.paragraph == own.paragraph && is_over
        });
        let base = near.and_then(|(id, ..)| node(*id));
        let xml = writer.write(base, &own.control, own.is_empty, Some(ids.next()));
        let p = writer.prefix;
        patch.insert(start, format!("<{p}sdt>{xml}<{p}sdtContent>"));
        patch.insert(end, format!("</{p}sdtContent></{p}sdt>"));
    }
    if hollow(&before.tree).is_empty() {
        for node in hollow(tree) {
            patch.delete(tree.span(node));
        }
    }
    if !patch.is_empty() {
        package.patch(main, patch)?;
    }
    for (node, value) in bound {
        binding::update(package, main, tree, node, &value)?;
    }
    Ok(())
}

/// Прежний текст элементов по номерам модели.
fn texts(paragraphs: &[SourceParagraph]) -> HashMap<u32, String> {
    let mut output: HashMap<u32, String> = HashMap::new();
    for paragraph in paragraphs {
        let mut at = 0;
        for run in paragraph.content.runs() {
            let text = &paragraph.content.text()[at..at + run.len];
            at += run.len;
            if let Some(control) = &run.format.control {
                output.entry(control.id).or_default().push_str(text);
            }
        }
    }
    output
}

/// Значение для связанных данных.
fn value(own: &Placed, text: &str) -> String {
    if own.is_empty {
        return String::new();
    }
    match &own.control.kind {
        ControlKind::Check(check) => check.is_on.to_string(),
        ControlKind::Date(date) => match &date.day {
            Some(day) => format!("{day}T00:00:00"),
            None => text.to_owned(),
        },
        ControlKind::List { items, .. } => {
            let known = items.iter().find(|item| item.text == text);
            known.map_or(text, |item| &item.value).to_owned()
        }
        ControlKind::Rich | ControlKind::Text => text.to_owned(),
    }
}

/// Убирает теги элемента, содержимое остаётся.
fn unwrap(tree: &XmlTree, node: NodeId, patch: &mut Patch) {
    let content = tree.child(node, ns::WORD, "sdtContent");
    let Some(inner) = content.and_then(|content| tree.inner(content)) else {
        return;
    };
    let span = tree.span(node);
    patch.delete(span.start..inner.start);
    patch.delete(inner.end..span.end);
}

/// Элементы внутри строк, из которых ушёл весь текст.
fn hollow(tree: &XmlTree) -> Vec<NodeId> {
    let all = tree.descendants_named(tree.root(), ns::WORD, "sdt");
    let all = all.filter(|node| {
        let parent = tree.parent(*node);
        let is_inline = parent.is_some_and(|parent| tree.is(parent, ns::WORD, "p"));
        let content = tree.child(*node, ns::WORD, "sdtContent");
        is_inline && content.is_some_and(|content| tree.elements(content).next().is_none())
    });
    all.collect()
}

/// Свободные номера `w:id`.
struct Ids {
    used: Vec<i64>,
    next: u32,
}

impl Ids {
    fn new(tree: &XmlTree) -> Self {
        let all = tree.descendants_named(tree.root(), ns::WORD, "sdtPr");
        let all = all.filter_map(|node| tree.child(node, ns::WORD, "id"));
        let used = all.filter_map(|node| attribute(tree, node, "val")?.parse().ok());
        Self {
            used: used.collect(),
            next: 1,
        }
    }

    fn next(&mut self) -> u32 {
        while self.used.contains(&i64::from(self.next)) {
            self.next += 1;
        }
        self.next += 1;
        self.next - 1
    }
}

/// Границы участков с текстом элемента. Снимаемые элементы не мешают.
fn edges(source: &Source, own: &Placed, loose: &[NodeId]) -> Result<(usize, usize), DocxError> {
    let tree = &source.tree;
    let paragraph = source.paragraphs.get(own.paragraph);
    let paragraph = paragraph.ok_or_else(unsupported)?;
    let is_over = |run: &&crate::source::SourceRun| {
        let text = run.text();
        !text.is_empty() && text.start < own.range.end && own.range.start < text.end
    };
    let runs: Vec<_> = paragraph.runs.iter().filter(is_over).collect();
    let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
        return Err(unsupported());
    };
    // Предки до абзаца, самый внешний первым.
    let ancestors = |node: NodeId| {
        let mut output = Vec::new();
        let mut parent = tree.parent(node);
        while let Some(node) = parent.filter(|node| *node != paragraph.node) {
            let is_loose = loose
                .iter()
                .any(|own| *own == node || tree.child(*own, ns::WORD, "sdtContent") == Some(node));
            if !is_loose {
                output.push(node);
            }
            parent = tree.parent(node);
        }
        output.reverse();
        output
    };
    let (outer, inner) = (ancestors(first.node), ancestors(last.node));
    let common = outer.iter().zip(&inner).take_while(|(a, b)| a == b).count();
    let start = outer
        .get(common)
        .map_or(first.span.start, |node| tree.span(*node).start);
    let end = inner
        .get(common)
        .map_or(last.span.end, |node| tree.span(*node).end);
    // Вместе с охватом внутрь не должен попасть чужой текст.
    let is_exact = paragraph.runs.iter().all(|run| {
        let text = run.text();
        let is_inside = start <= run.span.start && run.span.end <= end;
        let is_own = own.range.start <= text.start && text.end <= own.range.end;
        text.is_empty() || is_inside == is_own
    });
    match is_exact {
        true => Ok((start, end)),
        false => Err(unsupported()),
    }
}
