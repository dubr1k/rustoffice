//! Запись изменённого содержимого абзаца.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_i18n::Phrase;
use ro_math_format::omml;
use ro_opc::ns;
use ro_writer::{
    Alignment, Fragment, InlineObject, OBJECT, ObjectKind, RevisionKind, RevisionMark, TextFormat,
};

use super::align::{Step, align};
use super::edits::Edits;
use super::properties::Properties;
use super::revisions;
use super::whole::{self, restyle_whole};
use crate::DocxError;
use crate::source::{PieceKind, Source, SourceParagraph, SourceRun};

/// Что попадает в участок после правки.
enum Event {
    /// Часть исходного элемента с новым оформлением.
    Kept {
        piece: usize,
        text: Range<usize>,
        format: Option<TextFormat>,
    },
    New(Fragment),
}

/// Соседние элементы с одинаковым оформлением.
struct Group {
    format: TextFormat,
    xml: String,
    body: Body,
}

/// Чем заполнен участок.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Body {
    Text,
    /// Знак сноски. Поднят над строкой, поэтому стоит в своём участке.
    Note,
    /// Формула. Стоит рядом с участками, а не внутри них.
    Equation,
}

/// Новая часть строки: содержимое участка или целая формула.
struct Part {
    format: TextFormat,
    xml: String,
    is_equation: bool,
}

/// Новое содержимое формулы или поля.
struct Rewrite {
    span: Range<usize>,
    xml: String,
    /// Поле записано уже с новым оформлением, у формулы его ещё нет.
    is_styled: bool,
}

/// Правки неделимых объектов по началу их участка.
type Rewrites = BTreeMap<usize, Rewrite>;

/// Элемент, который охватывает исправленный текст.
enum Cover<'f> {
    /// Он есть в исходном файле.
    Known(NodeId),
    New(&'f RevisionMark),
}

impl Cover<'_> {
    fn node(&self) -> Option<NodeId> {
        match self {
            Self::Known(node) => Some(*node),
            Self::New(_) => None,
        }
    }
}

pub(super) struct ContentWriter<'a> {
    pub pictures: &'a std::collections::BTreeMap<String, String>,
    /// Открывающие теги новых ссылок по адресу.
    pub links: &'a std::collections::BTreeMap<String, String>,
    pub source: &'a Source,
    pub prefix: &'a str,
    /// Копия абзаца не повторяет закладки и знаки примечаний.
    pub copy: bool,
    /// Следующий свободный номер исправления.
    pub next_revision: &'a mut u32,
    /// Кроме формулы в абзаце ничего нет.
    pub is_alone: bool,
}

impl ContentWriter<'_> {
    /// Дополняет правки так, чтобы абзац получил новое содержимое. Возвращает
    /// текст, который надо поставить в конец абзаца.
    pub fn write(
        &mut self,
        paragraph: &SourceParagraph,
        content: &Fragment,
        edits: &mut Edits,
    ) -> Result<String, DocxError> {
        let steps = align(&paragraph.content, content);
        let mut events: Vec<Vec<Event>> = paragraph
            .runs
            .iter()
            .map(|run| kept_events(run, &steps, content))
            .collect::<Result<_, _>>()?;
        let mut tail = String::new();
        for step in steps
            .iter()
            .filter(|step| !step.kept && !step.new.is_empty())
        {
            let added = slice(content, step.new.clone())?;
            match target(paragraph, &step.old, &added) {
                Some(index) => {
                    let run = &paragraph.runs[index];
                    let at = insertion_place(run, &events[index], step.old.start);
                    events[index].insert(at, Event::New(added));
                }
                None => tail = self.fresh(&added, None)?,
            }
        }
        let released = self.released(paragraph, &events);
        for node in &released {
            self.release(*node, paragraph, &events, edits);
        }
        let mut rewrites = self.rewrites(paragraph, content)?;
        for (run, events) in paragraph.runs.iter().zip(&events) {
            self.run(run, events, &released, &mut rewrites, edits)?;
        }
        for rewrite in rewrites.into_values() {
            edits.replace(rewrite.span, rewrite.xml);
        }
        Ok(tail)
    }

    /// Формулы и поля остаются на месте, меняется только их содержимое.
    fn rewrites(
        &self,
        paragraph: &SourceParagraph,
        content: &Fragment,
    ) -> Result<Rewrites, DocxError> {
        let mut output = Rewrites::new();
        let known = paragraph.content.objects();
        for (object, format) in content.styled_objects() {
            let mut known = known.iter();
            let is_same =
                |other: &&InlineObject| other.origin.is_some() && other.origin == object.origin;
            let Some(before) = known.find(is_same) else {
                continue;
            };
            let is_field = object.code().is_some();
            let is_changed = match is_field {
                true => (before.code(), &before.label) != (object.code(), &object.label),
                false => object.equation.is_some() && before.equation != object.equation,
            };
            if !is_changed {
                continue;
            }
            let source = object
                .origin
                .and_then(|origin| self.source.objects.get(origin as usize));
            let run = source.and_then(|source| {
                let mut runs = paragraph.runs.iter();
                runs.find(|run| run.whole && run.span == source.span)
            });
            let written = run.and_then(|run| match &object.equation {
                Some(equation) => omml::write(self.tree(), run.node, equation),
                None => {
                    let inner = super::fields::xml(self.prefix, object, format)?;
                    let xml = self.run_xml(Some(run), &run.format, format, &inner);
                    Some((run.span.clone(), xml))
                }
            });
            let (source, (span, xml)) = source.zip(written).ok_or_else(unsupported_object)?;
            let rewrite = Rewrite {
                span,
                xml,
                is_styled: is_field,
            };
            output.insert(source.span.start, rewrite);
        }
        Ok(output)
    }

    fn tree(&self) -> &XmlTree {
        &self.source.tree
    }

    fn is_hidden(&self, run: &SourceRun, event: &Event) -> bool {
        matches!(event, Event::Kept { piece, .. } if run.pieces[*piece].kind == PieceKind::Hidden)
    }

    /// Охваты, в которых не осталось ни одного участка с их признаком.
    fn released(&self, paragraph: &SourceParagraph, events: &[Vec<Event>]) -> HashSet<NodeId> {
        let mut output = HashSet::new();
        for (run, events) in paragraph.runs.iter().zip(events) {
            if self.is_untouched(run, events) {
                continue;
            }
            output.extend(run.wrappers.iter().copied());
        }
        output.retain(|node| {
            let mut inside = paragraph
                .runs
                .iter()
                .zip(events)
                .filter(|(run, _)| run.wrappers.contains(node));
            !inside.any(|(run, events)| {
                events.iter().any(|event| match event {
                    _ if self.is_hidden(run, event) => false,
                    Event::Kept { format, .. } => {
                        self.belongs(*node, format.as_ref().unwrap_or(&run.format))
                    }
                    Event::New(added) => added
                        .runs()
                        .iter()
                        .any(|part| self.belongs(*node, &part.format)),
                })
            })
        });
        output
    }

    fn belongs(&self, wrapper: NodeId, format: &TextFormat) -> bool {
        self.link_node(format) == Some(wrapper) || self.revision_nodes(format).contains(&wrapper)
    }

    fn link_node(&self, format: &TextFormat) -> Option<NodeId> {
        let link = format.link.as_ref()?;
        self.source.links.get(link.origin? as usize).copied()
    }

    /// Открывающий тег новой ссылки. У ссылок из файла остаётся исходный.
    fn new_link(&self, format: &TextFormat) -> Option<&str> {
        let link = format.link.as_ref().filter(|link| link.origin.is_none())?;
        self.links.get(&link.target).map(String::as_str)
    }

    /// Исправления участка снаружи внутрь: вставка, затем её удаление.
    fn covers<'f>(&self, format: &'f TextFormat) -> Vec<Cover<'f>> {
        let marks = format.revision.iter().flat_map(RevisionMark::chain);
        let mut output: Vec<Cover<'f>> = marks
            .map(|mark| {
                let mut known = self.source.revisions.iter();
                match known.find(|(id, _)| *id == mark.id) {
                    Some((_, node)) => Cover::Known(*node),
                    None => Cover::New(mark),
                }
            })
            .collect();
        output.reverse();
        output
    }

    fn revision_nodes(&self, format: &TextFormat) -> Vec<NodeId> {
        let covers = self.covers(format).into_iter();
        covers.filter_map(|cover| cover.node()).collect()
    }

    /// Снимает теги охвата или удаляет его вместе с содержимым.
    fn release(
        &self,
        node: NodeId,
        paragraph: &SourceParagraph,
        events: &[Vec<Event>],
        edits: &mut Edits,
    ) {
        let tree = self.tree();
        let survives = paragraph.runs.iter().zip(events).any(|(run, events)| {
            run.wrappers.contains(&node)
                && events
                    .iter()
                    .any(|event| !self.copy || !self.is_hidden(run, event))
        });
        let runs = ["r", "hyperlink", "ins", "del", "moveFrom", "moveTo"];
        let only_runs = tree
            .elements(node)
            .all(|child| runs.iter().any(|name| tree.is(child, ns::WORD, name)));
        if !survives && (only_runs || self.copy) {
            edits.delete(tree.span(node));
        } else if let Some(inner) = tree.inner(node) {
            let span = tree.span(node);
            edits.delete(span.start..inner.start);
            edits.delete(inner.end..span.end);
        }
    }

    fn is_untouched(&self, run: &SourceRun, events: &[Event]) -> bool {
        let complete = run.pieces.iter().enumerate().all(|(index, piece)| {
            events.iter().any(|event| {
                matches!(event, Event::Kept { piece, text, .. }
                    if *piece == index && *text == run.pieces[index].text)
            }) || (piece.text.is_empty() && matches!(piece.kind, PieceKind::Text(_)))
        });
        let same = events.iter().all(|event| match event {
            Event::Kept { format, .. } => {
                format.as_ref().is_none_or(|format| *format == run.format)
            }
            Event::New(_) => false,
        });
        complete && same
    }

    fn run(
        &mut self,
        run: &SourceRun,
        events: &[Event],
        released: &HashSet<NodeId>,
        rewrites: &mut Rewrites,
        edits: &mut Edits,
    ) -> Result<(), DocxError> {
        let has_hidden = events.iter().any(|event| self.is_hidden(run, event));
        if self.is_untouched(run, events) && !(self.copy && has_hidden) {
            return Ok(());
        }
        if run.whole {
            return self.whole(run, events, released, rewrites, edits);
        }
        let visible = events.iter().any(|event| !self.is_hidden(run, event));
        if !visible && (self.copy || !has_hidden) {
            edits.delete(run.span.clone());
            return Ok(());
        }
        let unchanged_format = events.iter().all(|event| match event {
            Event::Kept { format, .. } => {
                format.as_ref().is_none_or(|format| *format == run.format)
            }
            Event::New(added) => {
                added.runs().iter().all(|part| part.format == run.format)
                    && !added
                        .text()
                        .contains(['\t', '\n', OBJECT, '\u{2011}', '\u{AD}'])
            }
        });
        let has_text = run
            .pieces
            .iter()
            .any(|piece| matches!(piece.kind, PieceKind::Text(_)));
        let has_new = events.iter().any(|event| matches!(event, Event::New(_)));
        if unchanged_format && (has_text || !has_new) {
            self.patch_texts(run, events, edits);
            return Ok(());
        }
        let raised = run
            .pieces
            .iter()
            .any(|piece| self.body(&self.tree().source()[piece.span.clone()]) == Body::Note);
        let groups = self.groups(run, events)?;
        let mut output = String::new();
        for group in &groups {
            let xml = match group.body {
                Body::Equation => group.xml.clone(),
                Body::Text if raised => self.lowered(run, &group.format, &group.xml),
                _ => self.run_xml(Some(run), &run.format, &group.format, &group.xml),
            };
            output.push_str(&self.placed(run, &group.format, xml, released)?);
        }
        edits.replace(run.span.clone(), output);
        Ok(())
    }

    /// Меняет только текст внутри `w:t`, остальной участок остаётся прежним.
    fn patch_texts(&self, run: &SourceRun, events: &[Event], edits: &mut Edits) {
        let first_text = run
            .pieces
            .iter()
            .position(|piece| matches!(piece.kind, PieceKind::Text(_)));
        let mut texts: Vec<String> = vec![String::new(); run.pieces.len()];
        let mut kept = vec![false; run.pieces.len()];
        let mut current = None;
        let mut pending = String::new();
        for event in events {
            match event {
                Event::Kept { piece, text, .. } => {
                    kept[*piece] = true;
                    if matches!(run.pieces[*piece].kind, PieceKind::Text(_)) {
                        if current != Some(*piece) {
                            texts[*piece].push_str(&std::mem::take(&mut pending));
                        }
                        current = Some(*piece);
                        texts[*piece].push_str(&self.text_of(run, *piece, text));
                    }
                }
                Event::New(added) => match current {
                    Some(piece) => texts[piece].push_str(added.text()),
                    None => pending.push_str(added.text()),
                },
            }
        }
        if let Some(piece) = first_text.filter(|_| !pending.is_empty()) {
            texts[piece].push_str(&pending);
        }
        for (index, piece) in run.pieces.iter().enumerate() {
            match piece.kind {
                PieceKind::Text(node) => {
                    if texts[index].is_empty() && !piece.text.is_empty() {
                        edits.delete(piece.span.clone());
                    } else if texts[index] != self.text_of(run, index, &piece.text) {
                        let name = self.tree().local_name(node);
                        edits.replace(piece.span.clone(), self.text_element(name, &texts[index]));
                    }
                }
                _ if !kept[index] || (self.copy && piece.kind == PieceKind::Hidden) => {
                    edits.delete(piece.span.clone());
                }
                _ => {}
            }
        }
    }

    /// Исходный текст части элемента.
    fn text_of(&self, run: &SourceRun, piece: usize, range: &Range<usize>) -> String {
        let piece = &run.pieces[piece];
        let PieceKind::Text(node) = piece.kind else {
            return String::new();
        };
        let text = crate::read::inline::node_text(self.tree(), node);
        let at = range.start - piece.text.start..range.end - piece.text.start;
        text.get(at).unwrap_or_default().to_owned()
    }

    fn text_element(&self, name: &str, text: &str) -> String {
        let space = if text.starts_with(' ') || text.ends_with(' ') || text.contains("  ") {
            " xml:space=\"preserve\""
        } else {
            ""
        };
        format!(
            "<{0}{name}{space}>{1}</{0}{name}>",
            self.prefix,
            escape_text(text)
        )
    }

    fn groups(&mut self, run: &SourceRun, events: &[Event]) -> Result<Vec<Group>, DocxError> {
        let mut groups: Vec<Group> = Vec::new();
        let mut pending = String::new();
        // Поле занимает отдельный участок: иначе соседний текст прочитался бы
        // как его часть.
        let field = format!("<{}fldChar ", self.prefix);
        let mut push = |format: &TextFormat, xml: &str, body: Body| match groups.last_mut() {
            Some(last)
                if last.format == *format
                    && last.body == body
                    && body != Body::Equation
                    && !last.xml.contains(&field)
                    && !xml.contains(&field) =>
            {
                last.xml.push_str(xml);
            }
            _ => groups.push(Group {
                format: format.clone(),
                xml: std::mem::take(&mut pending) + xml,
                body,
            }),
        };
        let mut leading = String::new();
        let mut started = false;
        for event in events {
            match event {
                Event::Kept {
                    piece,
                    text,
                    format,
                } => {
                    let source = &run.pieces[*piece];
                    let raw = &self.source.tree.source()[source.span.clone()];
                    let Some(format) = format else {
                        // Невидимый элемент остаётся рядом с соседом.
                        if !self.copy {
                            leading.push_str(raw);
                        }
                        continue;
                    };
                    let xml = match source.kind {
                        PieceKind::Text(node) => {
                            let name = text_name(format);
                            if *text == source.text && self.source.tree.local_name(node) == name {
                                raw.to_owned()
                            } else {
                                self.text_element(name, &self.text_of(run, *piece, text))
                            }
                        }
                        _ => raw.to_owned(),
                    };
                    let body = self.body(&xml);
                    push(format, &(std::mem::take(&mut leading) + &xml), body);
                    started = true;
                }
                Event::New(added) => {
                    for part in self.new_parts(added)? {
                        let mut xml = std::mem::take(&mut leading);
                        let body = match part.is_equation {
                            true => Body::Equation,
                            false => self.body(&part.xml),
                        };
                        // Невидимый элемент участка в формулу не попадает.
                        if part.is_equation && !xml.is_empty() {
                            push(&run.format, &std::mem::take(&mut xml), Body::Text);
                        }
                        push(&part.format, &(xml + &part.xml), body);
                        started = true;
                    }
                }
            }
        }
        if !leading.is_empty() || !started {
            push(&run.format, &leading, Body::Text);
        }
        Ok(groups)
    }

    /// Содержимое новых участков внутри `w:r` и формулы между ними.
    fn new_parts(&self, added: &Fragment) -> Result<Vec<Part>, DocxError> {
        let mut output = Vec::new();
        let part = |format: &TextFormat, xml: String, is_equation: bool| Part {
            format: format.clone(),
            xml,
            is_equation,
        };
        let mut objects = added.objects().iter();
        let mut at = 0;
        for run in added.runs() {
            let text = &added.text()[at..at + run.len];
            at += run.len;
            let mut xml = String::new();
            let mut plain = String::new();
            for symbol in text.chars() {
                let element = match symbol {
                    '\t' => format!("<{}tab/>", self.prefix),
                    '\n' => format!("<{}br/>", self.prefix),
                    '\u{2011}' => format!("<{}noBreakHyphen/>", self.prefix),
                    '\u{AD}' => format!("<{}softHyphen/>", self.prefix),
                    OBJECT => {
                        let object = objects.next();
                        if let Some(formula) = object.and_then(|object| self.formula(object)) {
                            self.flush(&mut plain, &run.format, &mut xml);
                            if !xml.is_empty() {
                                output.push(part(&run.format, std::mem::take(&mut xml), false));
                            }
                            output.push(part(&run.format, formula, true));
                            continue;
                        }
                        let known = object
                            .filter(|object| object.field.is_none() && object.number.is_none());
                        let known = known
                            .and_then(|object| object.origin)
                            .and_then(|origin| self.source.objects.get(origin as usize));
                        match (known, object.map(|object| object.kind)) {
                            (Some(known), _) if known.whole => {
                                return Err(unsupported_object());
                            }
                            (Some(known), _) => {
                                self.source.tree.source()[known.span.clone()].to_owned()
                            }
                            (
                                None,
                                Some(ObjectKind::Image | ObjectKind::Chart | ObjectKind::Shape),
                            ) => object
                                .and_then(|o| o.resource.as_ref())
                                .and_then(|n| self.pictures.get(n))
                                .cloned()
                                .ok_or_else(unsupported_object)?,
                            (None, Some(ObjectKind::Field)) => {
                                let field = object.and_then(|object| {
                                    super::fields::xml(self.prefix, object, &run.format)
                                });
                                let field = field.ok_or_else(unsupported_object)?;
                                self.flush(&mut plain, &run.format, &mut xml);
                                if !xml.is_empty() {
                                    output.push(part(&run.format, std::mem::take(&mut xml), false));
                                }
                                output.push(part(&run.format, field, false));
                                continue;
                            }
                            (None, Some(ObjectKind::PageBreak)) => {
                                format!("<{0}br {0}type=\"page\"/>", self.prefix)
                            }
                            (None, Some(ObjectKind::Footnote | ObjectKind::Endnote)) => {
                                object.map(|o| self.note_mark(o)).unwrap_or_default()
                            }
                            _ => return Err(unsupported_object()),
                        }
                    }
                    other => {
                        plain.push(other);
                        continue;
                    }
                };
                self.flush(&mut plain, &run.format, &mut xml);
                xml.push_str(&element);
            }
            self.flush(&mut plain, &run.format, &mut xml);
            if !xml.is_empty() {
                output.push(part(&run.format, xml, false));
            }
        }
        Ok(output)
    }

    /// Запись новой формулы или той, что пришла из другого абзаца.
    fn formula(&self, object: &InlineObject) -> Option<String> {
        let equation = object.equation.as_ref()?;
        let tree = self.tree();
        if let Some(origin) = object.origin {
            let known = self.source.objects.get(origin as usize)?;
            return omml::moved(tree, known.node, equation);
        }
        let prefix = tree.prefix_for(tree.root(), ns::MATH);
        let block = object.block.filter(|_| self.is_alone);
        let block = block.map(|block| match block {
            Alignment::Start => omml::Side::Start,
            Alignment::End => omml::Side::End,
            _ => omml::Side::Center,
        });
        Some(omml::create(
            prefix.as_deref(),
            self.prefix,
            equation,
            block,
        ))
    }

    fn note_mark(&self, object: &InlineObject) -> String {
        let name = match object.kind {
            ObjectKind::Endnote => "endnoteReference",
            _ => "footnoteReference",
        };
        let id = escape_attribute(&object.label);
        format!("<{0}{name} {0}id=\"{id}\"/>", self.prefix)
    }

    fn flush(&self, plain: &mut String, format: &TextFormat, xml: &mut String) {
        if !plain.is_empty() {
            xml.push_str(&self.text_element(text_name(format), plain));
            plain.clear();
        }
    }

    /// Знак сноски или обычное содержимое. Текст в записи всегда экранирован.
    fn body(&self, xml: &str) -> Body {
        let is_note = ["footnote", "endnote"]
            .iter()
            .any(|name| xml.starts_with(&format!("<{}{name}Reference", self.prefix)));
        match is_note {
            true => Body::Note,
            false => Body::Text,
        }
    }

    /// Текст, выделенный из участка со знаком сноски, встаёт на строку.
    fn lowered(&self, run: &SourceRun, format: &TextFormat, inner: &str) -> String {
        let mut properties = Properties::run(self.tree(), self.prefix, run.properties);
        properties.restyle(&run.format, format);
        properties.remove("vertAlign");
        format!("<{0}r>{1}{inner}</{0}r>", self.prefix, properties.to_xml())
    }

    fn run_xml(
        &self,
        run: Option<&SourceRun>,
        from: &TextFormat,
        to: &TextFormat,
        inner: &str,
    ) -> String {
        let tree = self.tree();
        let mut properties = Properties::run(tree, self.prefix, run.and_then(|run| run.properties));
        properties.restyle(from, to);
        let open = match run {
            Some(run) if !run.whole => tree.source()[tree.open_tag(run.node)].to_owned(),
            _ => format!("<{}r>", self.prefix),
        };
        format!("{open}{}{inner}</{}r>", properties.to_xml(), self.prefix)
    }

    /// Новые участки со своими ссылками и исправлениями.
    fn fresh(&mut self, added: &Fragment, near: Option<&SourceRun>) -> Result<String, DocxError> {
        let base = near.map(|run| run.format.clone()).unwrap_or_default();
        let mut output = String::new();
        for part in self.new_parts(added)? {
            let run = match part.is_equation {
                true => part.xml,
                false => self.run_xml(near, &base, &part.format, &part.xml),
            };
            output.push_str(&self.wrapped(&part.format, run, &[])?);
        }
        Ok(output)
    }

    /// Ставит участок в его ссылку и исправления. Охваты из `skip` уже стоят
    /// снаружи.
    fn wrapped(
        &mut self,
        format: &TextFormat,
        mut run: String,
        skip: &[NodeId],
    ) -> Result<String, DocxError> {
        for cover in self.covers(format).into_iter().rev() {
            run = match cover {
                Cover::Known(node) if skip.contains(&node) => run,
                Cover::Known(node) => self.wrap(node, &run),
                Cover::New(mark) => revisions::wrap(self.prefix, mark, self.next_revision, &run),
            };
        }
        // По схеме исправления стоят внутри ссылки, а не вокруг неё.
        if let Some(open) = self.new_link(format) {
            run = format!("{open}{run}</{}hyperlink>", self.prefix);
        } else if format.link.is_some() {
            let node = self.link_node(format).ok_or_else(unsupported_link)?;
            if !skip.contains(&node) {
                run = self.wrap(node, &run);
            }
        }
        Ok(run)
    }

    fn wrap(&mut self, node: NodeId, inner: &str) -> String {
        let open = self.reopened(node);
        format!("{open}{inner}</{}>", self.tree().qualified_name(node))
    }

    /// Открывающий тег охвата. Исправление получает новый номер.
    fn reopened(&mut self, node: NodeId) -> String {
        let tree = &self.source.tree;
        let tag = tree.open_tag(node);
        let mut open = tree.source()[tag.clone()].to_owned();
        if !tree.is(node, ns::WORD, "hyperlink") {
            let attributes = tree.attributes(node);
            let id = attributes
                .iter()
                .find(|a| a.local == "id" && a.namespace == ns::WORD);
            if let Some(id) = id {
                let at = id.value_range.start - tag.start..id.value_range.end - tag.start;
                open.replace_range(at, &self.next_revision.to_string());
                *self.next_revision += 1;
            }
        }
        open
    }

    /// Ставит участок в исходные охваты или выносит из них.
    fn placed(
        &mut self,
        run: &SourceRun,
        format: &TextFormat,
        xml: String,
        released: &HashSet<NodeId>,
    ) -> Result<String, DocxError> {
        let around: Vec<NodeId> = run
            .wrappers
            .iter()
            .copied()
            .filter(|node| !released.contains(node))
            .collect();
        if format.link == run.format.link && format.revision == run.format.revision {
            return Ok(xml);
        }
        let nodes = |format: &TextFormat| {
            let mut nodes = self.revision_nodes(format);
            nodes.extend(self.link_node(format));
            nodes
        };
        let wanted = nodes(format);
        // Признак задан снаружи элемента управления: вынести участок нельзя.
        let mut fixed = nodes(&run.format);
        fixed.retain(|node| !run.wrappers.contains(node));
        if !fixed.iter().all(|node| wanted.contains(node)) {
            return Err(unsupported_revision());
        }
        let is_linked = match self.new_link(format) {
            Some(_) => false,
            None => self
                .link_node(format)
                .is_none_or(|node| around.contains(&node) || fixed.contains(&node)),
        };
        // Новое исправление внутри прежних охватов их не разрывает.
        if is_linked && around.iter().all(|node| wanted.contains(node)) {
            let inside: Vec<NodeId> = around.iter().chain(&fixed).copied().collect();
            return self.wrapped(format, xml, &inside);
        }
        let mut output = String::new();
        for node in around.iter().rev() {
            output.push_str(&format!("</{}>", self.tree().qualified_name(*node)));
        }
        output.push_str(&self.wrapped(format, xml, &fixed)?);
        for node in &around {
            let open = self.reopened(*node);
            output.push_str(&open);
        }
        Ok(output)
    }

    /// Неделимый объект остаётся на месте, текст добавляется рядом.
    fn whole(
        &mut self,
        run: &SourceRun,
        events: &[Event],
        released: &HashSet<NodeId>,
        rewrites: &mut Rewrites,
        edits: &mut Edits,
    ) -> Result<(), DocxError> {
        let mut before = true;
        let mut kept = false;
        for event in events {
            match event {
                Event::Kept { format, .. } => {
                    before = false;
                    kept = true;
                    let look = |format: &TextFormat| TextFormat {
                        comments: Vec::new(),
                        bookmarks: Vec::new(),
                        control: None,
                        ..format.clone()
                    };
                    let Some(format) = format
                        .as_ref()
                        .filter(|format| look(format) != look(&run.format))
                    else {
                        continue;
                    };
                    let is_here =
                        format.link == run.format.link && format.revision == run.format.revision;
                    let rewrite = rewrites.remove(&run.span.start);
                    if let Some(field) = rewrite.as_ref().filter(|rewrite| rewrite.is_styled) {
                        let xml = match is_here {
                            true => field.xml.clone(),
                            false => self.placed(run, format, field.xml.clone(), released)?,
                        };
                        edits.replace(run.span.clone(), xml);
                        continue;
                    }
                    if is_here && rewrite.is_none() {
                        restyle_whole(self.tree(), self.prefix, run, format, edits);
                        continue;
                    }
                    let equation = rewrite.map(|rewrite| (rewrite.span, rewrite.xml));
                    let xml = whole::rewritten(self.tree(), self.prefix, run, format, equation)?;
                    let xml = self.placed(run, format, xml, released)?;
                    edits.replace(run.span.clone(), xml);
                }
                Event::New(added) => {
                    let mut output = String::new();
                    for part in self.new_parts(added)? {
                        let xml = match part.is_equation {
                            true => part.xml,
                            false => {
                                self.run_xml(None, &TextFormat::default(), &part.format, &part.xml)
                            }
                        };
                        output.push_str(&self.placed(run, &part.format, xml, released)?);
                    }
                    edits.insert(if before { run.span.start } else { run.span.end }, output);
                }
            }
        }
        if !kept {
            // Формула ушла в другое место и там записана целиком.
            rewrites.remove(&run.span.start);
            edits.delete(run.span.clone());
        }
        Ok(())
    }
}

fn text_name(format: &TextFormat) -> &'static str {
    match &format.revision {
        Some(mark) if mark.kind == RevisionKind::Deleted => "delText",
        _ => "t",
    }
}

fn slice(content: &Fragment, range: Range<usize>) -> Result<Fragment, DocxError> {
    content.slice(range).map_err(|_| unsupported_object())
}

/// Сохранившиеся части каждого элемента участка.
fn kept_events(
    run: &SourceRun,
    steps: &[Step],
    content: &Fragment,
) -> Result<Vec<Event>, DocxError> {
    let mut output = Vec::new();
    for (index, piece) in run.pieces.iter().enumerate() {
        if piece.text.is_empty() {
            if piece.kind == PieceKind::Hidden {
                output.push(Event::Kept {
                    piece: index,
                    text: piece.text.clone(),
                    format: None,
                });
            }
            continue;
        }
        for step in steps.iter().filter(|step| step.kept) {
            let start = piece.text.start.max(step.old.start);
            let end = piece.text.end.min(step.old.end);
            if start >= end {
                continue;
            }
            let shift = step.new.start;
            let fragment = slice(
                content,
                start - step.old.start + shift..end - step.old.start + shift,
            )?;
            let mut at = start;
            for part in fragment.runs() {
                output.push(Event::Kept {
                    piece: index,
                    text: at..at + part.len,
                    format: Some(part.format.clone()),
                });
                at += part.len;
            }
        }
    }
    Ok(output)
}

/// Участок, к которому относится вставка. Предпочитается такое же оформление.
fn target(paragraph: &SourceParagraph, old: &Range<usize>, added: &Fragment) -> Option<usize> {
    let at = old.start;
    let runs = || {
        paragraph
            .runs
            .iter()
            .enumerate()
            .filter(|(_, run)| !run.text().is_empty())
    };
    let inside = runs().find(|(_, run)| run.text().start < at && at < run.text().end);
    if let Some((index, _)) = inside {
        return Some(index);
    }
    let previous = runs().rfind(|(_, run)| run.text().end == at);
    let next = runs().find(|(_, run)| run.text().start == at);
    let format = added.runs().first().map(|run| &run.format);
    let same = |found: &Option<(usize, &SourceRun)>| {
        found
            .as_ref()
            .is_some_and(|(_, run)| !run.whole && Some(&run.format) == format)
    };
    let chosen = if same(&previous) {
        previous
    } else if same(&next) || !old.is_empty() || previous.is_none() {
        next.or(previous)
    } else {
        previous
    };
    chosen.map(|(index, _)| index)
}

/// Место вставки среди сохранившихся частей участка.
fn insertion_place(run: &SourceRun, events: &[Event], at: usize) -> usize {
    let mut place = 0;
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Kept { text, piece, .. } => {
                let hidden = run.pieces[*piece].kind == PieceKind::Hidden;
                let before = if hidden {
                    text.end < at || (text.end == at && at == run.text().start)
                } else {
                    text.end <= at
                };
                if before {
                    place = index + 1;
                }
            }
            Event::New(_) => place = place.max(index + 1),
        }
    }
    place
}

pub(super) fn unsupported_object() -> DocxError {
    DocxError::Unsupported(Phrase::new(
        "новый встроенный объект или его перенос в другой абзац",
        "a new embedded object or moving one to another paragraph",
    ))
}

fn unsupported_link() -> DocxError {
    DocxError::Unsupported(Phrase::new("новая гиперссылка", "a new hyperlink"))
}

fn unsupported_revision() -> DocxError {
    DocxError::Unsupported(Phrase::new(
        "исправление внутри элемента управления",
        "a tracked change inside a content control",
    ))
}
