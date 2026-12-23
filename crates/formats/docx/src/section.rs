//! Разделы. В DOCX свойства раздела лежат в его последнем абзаце, а
//! последнего раздела — в конце body. Тип перехода задан у того раздела,
//! который начинается. Незнакомые свойства остаются на месте.

use std::collections::{BTreeMap, HashMap};

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_writer::{Column, Columns, Document, PageSetup, Paragraph, ParagraphId, Place};
use ro_writer::{Section, SectionStart};

use crate::read::properties::length;
use crate::read::{attribute, child_value, is_on, toggle};
use crate::source::{Source, SourceParagraph, SourceSection};
use crate::write::metrics::update;
use crate::{DocxError, bands};

const STARTS: [(&str, SectionStart); 5] = [
    ("nextPage", SectionStart::NextPage),
    ("continuous", SectionStart::Continuous),
    ("evenPage", SectionStart::EvenPage),
    ("oddPage", SectionStart::OddPage),
    ("nextColumn", SectionStart::NextColumn),
];

/// Порядок частей `w:sectPr` задан схемой.
const ORDER: &[&str] = &[
    "headerReference",
    "footerReference",
    "footnotePr",
    "endnotePr",
    "type",
    "pgSz",
    "pgMar",
    "paperSrc",
    "pgBorders",
    "lnNumType",
    "pgNumType",
    "cols",
    "formProt",
    "vAlign",
    "noEndnote",
    "titlePg",
    "textDirection",
    "bidi",
    "rtlGutter",
    "docGrid",
    "printerSettings",
    "sectPrChange",
];

/// Читает разделы: исходные остаются в `Source`, абзацы получают копии.
pub fn read(
    bands: &mut bands::Reader<'_>,
    tree: &XmlTree,
    paragraphs: &mut [Paragraph],
    sources: &mut [SourceParagraph],
) -> Vec<SourceSection> {
    let mut output = Vec::new();
    for (paragraph, source) in paragraphs.iter_mut().zip(sources) {
        let node = source.properties;
        let node = node.and_then(|node| tree.child(node, ns::WORD, "sectPr"));
        // Граница раздела внутри таблицы не имеет смысла и просто остаётся.
        let Some(node) = node.filter(|_| paragraph.place == Place::Body) else {
            continue;
        };
        let origin = output.len();
        let section = section(bands, tree, node, origin);
        source.section = Some(origin);
        paragraph.section = Some(Box::new(section.clone()));
        output.push(SourceSection {
            node: Some(node),
            section,
        });
    }
    let last = tree.path(tree.root(), ns::WORD, &["body", "sectPr"]);
    let section = match last {
        Some(node) => section(bands, tree, node, output.len()),
        None => Section {
            origin: Some(output.len() as u32),
            ..Section::default()
        },
    };
    output.push(SourceSection {
        node: last,
        section,
    });
    output
}

fn section(bands: &mut bands::Reader<'_>, tree: &XmlTree, node: NodeId, origin: usize) -> Section {
    let start = child_value(tree, node, "type");
    let start = STARTS
        .iter()
        .find(|(name, _)| Some(*name) == start.as_deref());
    let number = tree.child(node, ns::WORD, "pgNumType");
    Section {
        start: start.map_or(SectionStart::NextPage, |(_, start)| *start),
        page: page_setup(tree, node),
        columns: columns(tree, node),
        has_first: toggle(tree, node, "titlePg").unwrap_or(false),
        number: number.and_then(|node| attribute(tree, node, "start")?.parse().ok()),
        bands: std::array::from_fn(|index| {
            let id = bands::reference(tree, node, index)?;
            let id = tree.attribute_ns(id, ns::REL, "id").unwrap_or_default();
            Some(bands.band(&id, index))
        }),
        origin: Some(origin as u32),
    }
}

fn page_setup(tree: &XmlTree, section: NodeId) -> PageSetup {
    let default = PageSetup::default();
    let size = tree.child(section, ns::WORD, "pgSz");
    let margins = tree.child(section, ns::WORD, "pgMar");
    let of = |node: Option<NodeId>, name, fallback: u32| {
        node.and_then(|node| length(tree, node, name))
            .map_or(fallback, |value| value.unsigned_abs())
    };
    let page = PageSetup {
        width: of(size, "w", default.width),
        height: of(size, "h", default.height),
        margin_top: of(margins, "top", default.margin_top),
        margin_bottom: of(margins, "bottom", default.margin_bottom),
        margin_left: of(margins, "left", default.margin_left),
        margin_right: of(margins, "right", default.margin_right),
        header: of(margins, "header", default.header),
        footer: of(margins, "footer", default.footer),
    };
    let across = page.margin_left.saturating_add(page.margin_right);
    let down = page.margin_top.saturating_add(page.margin_bottom);
    let is_usable = page.width > across.saturating_add(200)
        && page.height > down.saturating_add(200)
        && page.width.max(page.height) <= 31_680;
    if is_usable { page } else { default }
}

fn columns(tree: &XmlTree, section: NodeId) -> Columns {
    let Some(node) = tree.child(section, ns::WORD, "cols") else {
        return Columns::default();
    };
    let number = |node, name| length(tree, node, name).map(|value| value.unsigned_abs().min(31680));
    let gap = number(node, "space").unwrap_or(720);
    let mut own = Vec::new();
    if !is_on(attribute(tree, node, "equalWidth").as_deref()) {
        let known = tree.children_named(node, ns::WORD, "col");
        own.extend(known.take(45).map(|column| Column {
            width: number(column, "w").unwrap_or(0),
            gap: number(column, "space").unwrap_or(0),
        }));
    }
    let count = match own.len() {
        0 => attribute(tree, node, "num").and_then(|count| count.parse().ok()),
        count => u8::try_from(count).ok(),
    };
    Columns {
        count: count.unwrap_or(1).clamp(1, 45),
        gap,
        own,
    }
}

/// Записанные заново разделы.
#[derive(Default)]
pub struct Changed {
    /// По последнему абзацу раздела.
    pub ends: BTreeMap<ParagraphId, String>,
    pub last: Option<String>,
}

/// Готовит изменившиеся разделы и части их новых колонтитулов.
pub fn prepare(
    package: &mut Package,
    main: &str,
    source: &Source,
    document: &Document,
) -> Result<Changed, DocxError> {
    let mut output = Changed::default();
    let places: HashMap<ParagraphId, usize> = document
        .paragraphs()
        .iter()
        .filter_map(|p| Some((p.id, p.origin? as usize)))
        .collect();
    let sections: Vec<_> = document.sections().collect();
    let mut parts = bands::Parts::new(main, source, document);
    for (end, section) in sections {
        let known = match end {
            Some(id) => places
                .get(&id)
                .and_then(|at| source.paragraphs.get(*at)?.section),
            None => source.sections.len().checked_sub(1),
        };
        let known = known.and_then(|at| source.sections.get(at));
        if known.is_some_and(|known| known.section == *section) {
            continue;
        }
        let base = section
            .origin
            .and_then(|at| source.sections.get(at as usize));
        let xml = render(package, &source.tree, base, section, &mut parts)?;
        match end {
            Some(id) => drop(output.ends.insert(id, xml)),
            None => output.last = Some(xml),
        }
    }
    Ok(output)
}

fn render(
    package: &mut Package,
    tree: &XmlTree,
    base: Option<&SourceSection>,
    section: &Section,
    parts: &mut bands::Parts<'_>,
) -> Result<String, DocxError> {
    let node = base.and_then(|base| base.node);
    // Без исходных свойств всё пишется явно.
    let old = base.filter(|_| node.is_some()).map(|base| &base.section);
    let child = |name| node.and_then(|node| tree.child(node, ns::WORD, name));
    let mut children = Vec::new();
    for item in node.into_iter().flat_map(|node| tree.elements(node)) {
        let name = tree.local_name(item);
        let name = match name {
            "headerReference" | "footerReference" => {
                let kind = attribute(tree, item, "type").unwrap_or_default();
                format!("{name}:{kind}")
            }
            _ => name.to_owned(),
        };
        children.push((name, tree.raw(item).to_owned()));
    }
    let mut parts_of = Children(children);
    for (index, band) in section.bands.iter().enumerate() {
        let name = bands::key(index);
        let known = old.and_then(|old| old.bands[index].as_ref());
        match band {
            None => parts_of.put(&name, None),
            Some(band) if known == Some(band) => {}
            Some(band) => {
                let id = parts.write(package, index, band)?;
                parts_of.put(&name, Some(bands::link(index, &id)));
            }
        }
    }
    if old.is_none_or(|old| old.start != section.start) {
        let known = STARTS.iter().find(|(_, start)| *start == section.start);
        let value = known.map(|(name, _)| (*name).to_owned());
        let xml = update(tree, child("type"), "type", &[("val", value)]);
        parts_of.put("type", Some(xml));
    }
    let page = section.page;
    let before = old.map(|old| old.page);
    if before.is_none_or(|old| (old.width, old.height) != (page.width, page.height)) {
        let orient = match page.width > page.height {
            true => "landscape",
            false => "portrait",
        };
        let values = [
            ("w", Some(page.width.to_string())),
            ("h", Some(page.height.to_string())),
            ("orient", Some(orient.to_owned())),
        ];
        parts_of.put("pgSz", Some(update(tree, child("pgSz"), "pgSz", &values)));
    }
    if before.is_none_or(|old| margins(old) != margins(page)) {
        let known = child("pgMar");
        let own = margins(page)
            .into_iter()
            .zip(margins(before.unwrap_or_default()));
        let mut values: Vec<_> = own
            .filter(|(new, old)| new != old || known.is_none())
            .map(|((name, value), _)| (name, Some(value.to_string())))
            .collect();
        if known.is_none() {
            values.push(("gutter", Some("0".to_owned())));
        }
        parts_of.put("pgMar", Some(update(tree, known, "pgMar", &values)));
    }
    if old.and_then(|old| old.number) != section.number {
        let known = child("pgNumType");
        // Формат номера остаётся, а пустой элемент не нужен.
        let is_bare = known.is_none_or(|node| {
            let names = tree.attributes(node);
            names.iter().all(|attribute| attribute.local == "start")
        });
        let start = section.number.map(|number| number.to_string());
        let is_gone = start.is_none() && is_bare;
        let xml = (!is_gone).then(|| update(tree, known, "pgNumType", &[("start", start)]));
        parts_of.put("pgNumType", xml);
    }
    if old.is_none_or(|old| old.columns != section.columns) {
        parts_of.put(
            "cols",
            Some(write_columns(tree, child("cols"), &section.columns)),
        );
    }
    if old.is_some_and(|old| old.has_first) != section.has_first {
        let xml = format!("<w:titlePg xmlns:w=\"{}\"/>", ns::WORD);
        parts_of.put("titlePg", section.has_first.then_some(xml));
    }
    let (open, close) = match node {
        Some(node) => {
            let open = &tree.source()[tree.open_tag(node)];
            let open = open.trim_end_matches('>').trim_end_matches('/');
            (open.to_owned(), tree.qualified_name(node).to_owned())
        }
        None => (
            format!("<w:sectPr xmlns:w=\"{}\"", ns::WORD),
            "w:sectPr".to_owned(),
        ),
    };
    let inner: String = parts_of.0.into_iter().map(|(_, xml)| xml).collect();
    Ok(format!("{open}>{inner}</{close}>"))
}

fn margins(page: PageSetup) -> [(&'static str, u32); 6] {
    [
        ("top", page.margin_top),
        ("right", page.margin_right),
        ("bottom", page.margin_bottom),
        ("left", page.margin_left),
        ("header", page.header),
        ("footer", page.footer),
    ]
}

fn write_columns(tree: &XmlTree, node: Option<NodeId>, columns: &Columns) -> String {
    let is_plain = node.is_none_or(|node| tree.elements(node).next().is_none());
    let is_equal = columns.own.is_empty();
    let values = [
        ("num", columns.count.to_string()),
        ("space", columns.gap.to_string()),
        ("equalWidth", u8::from(is_equal).to_string()),
    ];
    if is_plain && is_equal {
        let values = values.map(|(name, value)| (name, Some(value)));
        return update(tree, node, "cols", &values);
    }
    let mut xml = format!("<w:cols xmlns:w=\"{}\"", ns::WORD);
    for (name, value) in values {
        xml.push_str(&format!(" w:{name}=\"{value}\""));
    }
    // Черта между колонками от их ширины не зависит.
    let has_line = node.and_then(|node| attribute(tree, node, "sep"));
    if has_line.is_some_and(|value| is_on(Some(&value))) {
        xml.push_str(" w:sep=\"1\"");
    }
    xml.push('>');
    for column in &columns.own {
        let (width, gap) = (column.width, column.gap);
        xml.push_str(&format!("<w:col w:w=\"{width}\" w:space=\"{gap}\"/>"));
    }
    xml + "</w:cols>"
}

/// Части `w:sectPr` по порядку схемы.
struct Children(Vec<(String, String)>);

impl Children {
    fn put(&mut self, name: &str, xml: Option<String>) {
        let known = self.0.iter().position(|(known, _)| known == name);
        match (known, xml) {
            (Some(at), Some(xml)) => self.0[at].1 = xml,
            (Some(at), None) => drop(self.0.remove(at)),
            (None, None) => {}
            (None, Some(xml)) => {
                let rank = |name: &str| {
                    let name = name.split(':').next().unwrap_or_default();
                    let known = ORDER.iter().position(|known| *known == name);
                    known.unwrap_or(ORDER.len())
                };
                let own = rank(name);
                let at = self.0.iter().position(|(known, _)| rank(known) > own);
                let at = at.unwrap_or(self.0.len());
                self.0.insert(at, (name.to_owned(), xml));
            }
        }
    }
}
