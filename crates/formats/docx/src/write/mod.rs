//! Перенос изменений модели в исходный XML.

mod align;
mod borders;
pub(crate) mod charts;
mod content;
mod edits;
mod fields;
mod headings;
pub(crate) mod leftovers;
pub(crate) mod links;
pub(crate) mod metrics;
pub(crate) mod notes;
pub(crate) mod numbering;
pub(crate) mod pictures;
mod properties;
mod revisions;
pub(crate) mod settings;
pub(crate) mod shapes;
pub(crate) mod sizing;
pub(crate) mod styles;
mod tables;
mod verify;
mod whole;

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{Document, Fragment, Paragraph, ParagraphFormat, Place, Style};

use crate::DocxError;
use crate::section::Changed;
use crate::source::{Source, SourceParagraph};
use content::ContentWriter;
use edits::Edits;
use properties::Properties;
use tables::Tables;

pub(crate) use verify::verify;

/// Где окажется абзац модели в файле.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// Правится исходный элемент.
    Kept(usize),
    /// Исходный элемент целиком переезжает в другую ячейку.
    Moved(usize),
    /// Новый элемент по образцу исходного.
    Added(Option<usize>),
}

pub(crate) fn changes(
    source: &Source,
    document: &Document,
    pictures: &BTreeMap<String, String>,
    links: &BTreeMap<String, String>,
    sections: &Changed,
) -> Result<Patch, DocxError> {
    let root = source.tree.root();
    let mut writer = Writer {
        pictures,
        links,
        sections,
        source,
        document,
        prefix: source.tree.prefix(root).to_owned(),
        next_revision: revisions::next_number(&source.tree),
    };
    let mut tables = Tables::new(source, document);
    let fates = fates(source, document, &tables);
    let mut edits = Edits::default();
    let leftovers = writer.remove_missing(&fates, &mut edits);
    let mut paragraphs = document.paragraphs().iter().zip(&fates).enumerate();
    for (index, (paragraph, fate)) in &mut paragraphs {
        match fate {
            Fate::Kept(at) => {
                let extra = leftovers.get(at).map_or("", String::as_str);
                writer.update(&source.paragraphs[*at], paragraph, extra, &mut edits)?;
            }
            Fate::Moved(_) | Fate::Added(_) => {
                let xml = match fate {
                    Fate::Moved(at) => {
                        let extra = leftovers.get(at).map_or("", String::as_str);
                        writer.transfer(&source.paragraphs[*at], paragraph, extra)?
                    }
                    Fate::Added(template) => writer.create(*template, paragraph)?,
                    Fate::Kept(_) => continue,
                };
                if let Some(xml) = tables.take(paragraph.place, xml) {
                    let at = writer.place(&fates, index..index + 1, paragraph.place, &tables);
                    edits.insert(at, xml);
                } else if let Some((number, xml)) = tables.finished(index, &writer.prefix) {
                    // Таблица новой ячейки попадает в неё вместе с абзацами.
                    let place = document.tables[number].place;
                    if let Some(xml) = tables.take(place, xml) {
                        let range = tables.range(number);
                        edits.insert(writer.place(&fates, range, place, &tables), xml);
                    }
                }
            }
        }
    }
    tables.write(source, &writer.prefix, &mut edits)?;
    if let Some(xml) = &sections.last {
        let tree = &source.tree;
        let known = source.sections.last().and_then(|known| known.node);
        let body = tree.child(root, ns::WORD, "body");
        match (known, body.and_then(|body| tree.inner(body))) {
            (Some(node), _) => edits.replace(tree.span(node), xml),
            (None, Some(inner)) => edits.insert(inner.end, xml),
            (None, None) => return Err(DocxError::NotDocument("body".into())),
        }
    }
    Ok(edits.into_patch(0))
}

/// Исходный элемент остаётся на месте, если порядок абзацев не изменился.
/// В объединённую ячейку он переезжает вместе с закладками и объектами.
fn fates(source: &Source, document: &Document, tables: &Tables<'_>) -> Vec<Fate> {
    let mut next = 0;
    let mut used = HashSet::new();
    document
        .paragraphs()
        .iter()
        .map(|paragraph| {
            let origin = paragraph.origin.map(|origin| origin as usize);
            let known = origin.and_then(|at| source.paragraphs.get(at));
            match (origin, known) {
                (Some(at), Some(known)) if used.insert(at) => {
                    if at >= next && tables.moved(known.place) == Some(paragraph.place) {
                        next = at + 1;
                        Fate::Kept(at)
                    } else {
                        Fate::Moved(at)
                    }
                }
                _ => Fate::Added(origin.or(paragraph.template.map(|at| at as usize))),
            }
        })
        .collect()
}

struct Writer<'a> {
    pictures: &'a BTreeMap<String, String>,
    links: &'a BTreeMap<String, String>,
    sections: &'a Changed,
    source: &'a Source,
    document: &'a Document,
    prefix: String,
    next_revision: u32,
}

impl Writer<'_> {
    /// Удаляет исчезнувшие абзацы. Закладки и знаки примечаний из них
    /// переходят к соседнему абзацу, чтобы ссылки на них не оборвались.
    fn remove_missing(&self, fates: &[Fate], edits: &mut Edits) -> BTreeMap<usize, String> {
        let mut kept: Vec<usize> = fates
            .iter()
            .filter_map(|fate| match fate {
                Fate::Kept(at) | Fate::Moved(at) => Some(*at),
                Fate::Added(_) => None,
            })
            .collect();
        kept.sort_unstable();
        let moved = fates.iter().filter_map(|fate| match fate {
            Fate::Moved(at) => Some(*at),
            _ => None,
        });
        for index in moved {
            edits.delete(self.source.tree.span(self.source.paragraphs[index].node));
        }
        let mut leftovers: BTreeMap<usize, String> = BTreeMap::new();
        for (index, paragraph) in self.source.paragraphs.iter().enumerate() {
            let Err(place) = kept.binary_search(&index) else {
                continue;
            };
            edits.delete(self.source.tree.span(paragraph.node));
            let neighbour = place
                .checked_sub(1)
                .or((place < kept.len()).then_some(place));
            let markers = self.markers(paragraph);
            if let Some(neighbour) = neighbour.filter(|_| !markers.is_empty()) {
                leftovers
                    .entry(kept[neighbour])
                    .or_default()
                    .push_str(&markers);
            }
        }
        leftovers
    }

    fn markers(&self, paragraph: &SourceParagraph) -> String {
        let tree = &self.source.tree;
        let mut output = String::new();
        for node in tree.descendants(paragraph.node) {
            if tree.namespace(node) != ns::WORD {
                continue;
            }
            let reference = tree.local_name(node) == "r"
                && tree.child(node, ns::WORD, "commentReference").is_some();
            if reference || is_marker(tree.local_name(node)) {
                output.push_str(tree.raw(node));
            }
        }
        output
    }

    /// Точка вставки нового абзаца или таблицы: рядом с соседом из того же
    /// места. `own` — номера вставляемых абзацев.
    fn place(&self, fates: &[Fate], own: Range<usize>, place: Place, tables: &Tables<'_>) -> usize {
        let paragraphs = self.document.paragraphs();
        if place == Place::Body {
            return self.block_place(fates, own.start, tables);
        }
        let tree = &self.source.tree;
        let kept = |at: usize| match fates[at] {
            Fate::Kept(origin) if paragraphs[at].place == place => {
                Some(tree.span(self.source.paragraphs[origin].node))
            }
            _ => None,
        };
        // Новые абзацы подряд встают за одним и тем же соседом.
        let adjacent = (0..own.start)
            .rev()
            .find(|at| matches!(fates[*at], Fate::Kept(_)) || paragraphs[*at].place != place);
        if let Some(span) = adjacent.and_then(kept) {
            return span.end;
        }
        if let Some(span) = (own.end..paragraphs.len()).find_map(kept) {
            return span.start;
        }
        if let Some(span) = (0..own.start).rev().find_map(kept) {
            return span.end;
        }
        let same = self
            .source
            .paragraphs
            .iter()
            .find(|known| tables.moved(known.place) == Some(place));
        let first = same.or(self.source.paragraphs.first());
        first.map_or(0, |known| tree.span(known.node).start)
    }

    /// Место нового блока между абзацами и таблицами: за ближайшим
    /// предыдущим из исходного файла, а без него — перед следующим.
    fn block_place(&self, fates: &[Fate], index: usize, tables: &Tables<'_>) -> usize {
        let tree = &self.source.tree;
        let paragraphs = self.document.paragraphs();
        let span = |at: usize| match (paragraphs[at].place, fates[at]) {
            (Place::Body, Fate::Kept(origin)) => {
                Some(tree.span(self.source.paragraphs[origin].node))
            }
            (Place::Cell { table, .. }, _) => {
                let mut outer = self.source.tables[tables.source(table)?].node;
                let mut node = outer;
                while let Some(parent) = tree.parent(node) {
                    if tree.is(parent, ns::WORD, "tbl") {
                        outer = parent;
                    }
                    node = parent;
                }
                Some(tree.span(outer))
            }
            _ => None,
        };
        let before = (0..index).rev().find_map(span).map(|span| span.end);
        let after = || (index + 1..paragraphs.len()).find_map(span);
        before
            .or_else(|| after().map(|span| span.start))
            .or_else(|| {
                let first = self.source.paragraphs.first()?;
                Some(tree.span(first.node).start)
            })
            // В документе ещё нет ни абзацев, ни таблиц.
            .or_else(|| {
                let body = tree.child(tree.root(), ns::WORD, "body")?;
                Some(tree.inner(body)?.start)
            })
            .unwrap_or(0)
    }

    fn style(&self, id: Option<&str>) -> Option<&Style> {
        self.document.style(id?)
    }

    /// Свойства абзаца, если они изменились.
    fn properties(
        &mut self,
        known: &SourceParagraph,
        paragraph: &Paragraph,
        copy: bool,
    ) -> Option<String> {
        let list = paragraph
            .list
            .as_ref()
            .map(|mark| (mark.list.clone(), mark.level));
        let section = self.sections.ends.get(&paragraph.id);
        let same = known.style == paragraph.style
            && known.format == paragraph.format
            && known.list == list
            && known.mark == paragraph.mark
            && section.is_none()
            && paragraph.section.is_some() == known.section.is_some();
        if same && !copy {
            return None;
        }
        let tree = &self.source.tree;
        // У копии абзаца свои номера исправлений.
        let mark = (copy || known.mark != paragraph.mark).then(|| {
            let mark = paragraph.mark.as_ref();
            let mark = revisions::paragraph(&self.prefix, mark, &mut self.next_revision);
            mark + &revisions::plain_mark(tree, known.properties)
        });
        let mut properties = Properties::paragraph(tree, &self.prefix, known.properties);
        if copy {
            properties.forget_identity(tree, known.properties);
        }
        if let Some(mark) = mark {
            let look = match mark.is_empty() {
                true => mark,
                false => format!("<{0}rPr>{mark}</{0}rPr>", self.prefix),
            };
            properties.put("rPr", look);
        }
        if known.style != paragraph.style {
            properties.set_style(paragraph.style.as_deref());
        }
        properties.metrics(tree, known.properties, &known.format, &paragraph.format);
        match section {
            Some(xml) => properties.set("sectPr", xml.clone()),
            None if paragraph.section.is_none() && known.section.is_some() => {
                properties.remove("sectPr");
            }
            None => {}
        }
        properties.pagination(&known.format, &paragraph.format);
        if known.format.alignment != paragraph.format.alignment {
            properties.set_alignment(paragraph.format.alignment);
        }
        if known.list != list || known.style != paragraph.style {
            self.set_list(&mut properties, paragraph, list);
        }
        Some(properties.to_xml())
    }

    fn set_list(
        &self,
        properties: &mut Properties,
        paragraph: &Paragraph,
        list: Option<(String, u8)>,
    ) {
        let style = self
            .style(paragraph.style.as_deref())
            .and_then(|style| style.list.clone());
        match &list {
            _ if style == list => properties.set_list(None),
            Some((list, level)) => properties.set_list(Some((list, *level))),
            None => properties.set_list(Some(("0", 0))),
        }
    }

    fn update(
        &mut self,
        known: &SourceParagraph,
        paragraph: &Paragraph,
        extra: &str,
        edits: &mut Edits,
    ) -> Result<(), DocxError> {
        let properties = self.properties(known, paragraph, false);
        if known.content == paragraph.content && properties.is_none() && extra.is_empty() {
            return Ok(());
        }
        let source = self.source;
        let tree = &source.tree;
        let mut tail = extra.to_owned();
        if known.content != paragraph.content {
            tail.insert_str(0, &self.content(known, paragraph, false, edits)?);
        }
        let Some(inner) = tree.inner(known.node) else {
            let body = properties.unwrap_or_default() + &tail;
            edits.replace(tree.span(known.node), expand(tree, known.node, &body));
            return Ok(());
        };
        if let Some(xml) = properties {
            match known.properties {
                Some(node) => edits.replace(tree.span(node), xml),
                None => edits.insert(inner.start, xml),
            }
        }
        edits.insert(inner.end, tail);
        Ok(())
    }

    fn content(
        &mut self,
        known: &SourceParagraph,
        paragraph: &Paragraph,
        copy: bool,
        edits: &mut Edits,
    ) -> Result<String, DocxError> {
        let mut writer = ContentWriter {
            pictures: self.pictures,
            links: self.links,
            source: self.source,
            prefix: &self.prefix,
            copy,
            next_revision: &mut self.next_revision,
            is_alone: paragraph.len() == ro_writer::OBJECT.len_utf8(),
        };
        writer.write(known, &paragraph.content, edits)
    }

    /// Исходный абзац со всеми частями и правками для нового места.
    fn transfer(
        &mut self,
        known: &SourceParagraph,
        paragraph: &Paragraph,
        extra: &str,
    ) -> Result<String, DocxError> {
        let mut edits = Edits::default();
        self.update(known, paragraph, extra, &mut edits)?;
        self.cut(known, edits)
    }

    /// Текст исходного абзаца после правок.
    fn cut(&self, known: &SourceParagraph, edits: Edits) -> Result<String, DocxError> {
        let tree = &self.source.tree;
        let span = tree.span(known.node);
        let patch = edits.into_patch(span.start);
        patch.apply(&tree.source()[span]).map_err(|error| {
            DocxError::Package(ro_opc::OpcError::Patch {
                part: "document.xml".into(),
                error,
            })
        })
    }

    /// Строит абзац из копии образца, чтобы не потерять незнакомые свойства.
    fn create(
        &mut self,
        template: Option<usize>,
        paragraph: &Paragraph,
    ) -> Result<String, DocxError> {
        let source = self.source;
        let tree = &source.tree;
        let Some(known) = template.and_then(|at| source.paragraphs.get(at)) else {
            return self.blank(paragraph);
        };
        let mut edits = Edits::default();
        for attribute in tree.attributes(known.node) {
            if matches!(attribute.local, "paraId" | "textId") {
                edits.delete(attribute.full_range);
            }
        }
        let properties = self.properties(known, paragraph, true).unwrap_or_default();
        let tail = self.content(known, paragraph, true, &mut edits)?;
        let Some(inner) = tree.inner(known.node) else {
            return Ok(expand(tree, known.node, &(properties + &tail)));
        };
        self.forget_markers(known, &mut edits);
        match known.properties {
            Some(node) => edits.replace(tree.span(node), properties),
            None => edits.insert(inner.start, properties),
        }
        edits.insert(inner.end, tail);
        self.cut(known, edits)
    }

    /// Абзац без образца: только известные модели свойства.
    fn blank(&mut self, paragraph: &Paragraph) -> Result<String, DocxError> {
        let known = SourceParagraph {
            node: self.source.tree.root(),
            properties: None,
            content: Fragment::default(),
            place: paragraph.place,
            style: None,
            format: ParagraphFormat::default(),
            list: None,
            section: None,
            mark: None,
            runs: Vec::new(),
        };
        let properties = self.properties(&known, paragraph, false);
        let tail = self.content(&known, paragraph, true, &mut Edits::default())?;
        let properties = properties.unwrap_or_default();
        let prefix = &self.prefix;
        Ok(format!("<{prefix}p>{properties}{tail}</{prefix}p>"))
    }

    fn forget_markers(&self, known: &SourceParagraph, edits: &mut Edits) {
        let tree = &self.source.tree;
        for node in tree.descendants(known.node) {
            if tree.namespace(node) != ns::WORD {
                continue;
            }
            let name = tree.local_name(node);
            if name == "sdt" {
                self.unwrap_outer(node, edits);
            }
            let duplicate = name == "id"
                && tree
                    .parent(node)
                    .is_some_and(|parent| tree.is(parent, ns::WORD, "sdtPr"));
            if is_marker(name) || name == "proofErr" || duplicate {
                edits.delete(tree.span(node));
            }
        }
    }

    /// Снимает с копии элемент управления, внутри которого есть другие. Модель
    /// его не знает, а без вложенных он прочитался бы как новый.
    fn unwrap_outer(&self, node: NodeId, edits: &mut Edits) {
        let tree = &self.source.tree;
        let content = tree.child(node, ns::WORD, "sdtContent");
        let Some((content, inner)) = content.and_then(|own| Some((own, tree.inner(own)?))) else {
            return;
        };
        let mut nested = tree.descendants_named(content, ns::WORD, "sdt");
        if nested.next().is_some() {
            let span = tree.span(node);
            edits.delete(span.start..inner.start);
            edits.delete(inner.end..span.end);
        }
    }
}

pub(crate) fn is_marker(name: &str) -> bool {
    matches!(
        name,
        "bookmarkStart"
            | "bookmarkEnd"
            | "commentRangeStart"
            | "commentRangeEnd"
            | "permStart"
            | "permEnd"
    )
}

/// Открывает пустой элемент `<w:p/>` и помещает в него содержимое.
pub(crate) fn expand(tree: &XmlTree, node: NodeId, body: &str) -> String {
    let tag = &tree.source()[tree.open_tag(node)];
    let name = tree.qualified_name(node);
    let open = tag.trim_end_matches("/>").trim_end();
    format!("{open}>{body}</{name}>")
}
