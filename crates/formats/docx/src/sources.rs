//! Источники литературы: часть `customXml` с корнем `b:Sources`.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::{Package, ns};
use ro_writer::{Authors, Document, Person, Source, SourceField, SourceKind, SourceStyle, Sources};

use crate::DocxError;
use crate::write::expand;

const SPACE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
const PROPERTIES: &str = "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n";
/// Номер новой части. Источники в файле одни, поэтому он постоянный.
const ITEM: &str = "{6C1E5A52-7C0E-4E0B-9A54-2D3B6C7F8E11}";

const KINDS: [(SourceKind, &str); 9] = [
    (SourceKind::Book, "Book"),
    (SourceKind::Section, "BookSection"),
    (SourceKind::Article, "JournalArticle"),
    (SourceKind::Magazine, "ArticleInAPeriodical"),
    (SourceKind::Conference, "ConferenceProceedings"),
    (SourceKind::Report, "Report"),
    (SourceKind::Site, "InternetSite"),
    (SourceKind::Page, "DocumentFromInternetSite"),
    (SourceKind::Other, "Misc"),
];

/// Дата обращения лежит в трёх элементах: год, месяц и день.
const ACCESSED: [&str; 3] = ["YearAccessed", "MonthAccessed", "DayAccessed"];

/// Элемент поля. Издание у каждого вида источника называется по-своему.
fn element(field: SourceField, kind: SourceKind) -> Option<&'static str> {
    Some(match field {
        SourceField::Title => "Title",
        SourceField::Year => "Year",
        SourceField::City => "City",
        SourceField::Publisher => "Publisher",
        SourceField::Volume => "Volume",
        SourceField::Edition => "Edition",
        SourceField::Doi => "DOI",
        SourceField::Isbn => "StandardNumber",
        SourceField::Issue => "Issue",
        SourceField::Pages => "Pages",
        SourceField::Url => "URL",
        SourceField::Accessed => return None,
        SourceField::Container => match kind {
            SourceKind::Section => "BookTitle",
            SourceKind::Article => "JournalName",
            SourceKind::Magazine => "PeriodicalTitle",
            SourceKind::Conference => "ConferenceName",
            SourceKind::Site | SourceKind::Page => "InternetSiteTitle",
            SourceKind::Book | SourceKind::Report | SourceKind::Other => "PublicationTitle",
        },
    })
}

fn is_sources(tree: &XmlTree) -> bool {
    tree.is(tree.root(), SPACE, "Sources")
}

/// Часть с источниками. Остальные части `customXml` чужие.
fn part(package: &Package, main: &str) -> Result<Option<(String, XmlTree)>, DocxError> {
    for relation in package.relationships(main)? {
        if !relation.is_kind("customXml")
            || relation.is_external()
            || !package.contains(&relation.target)
        {
            continue;
        }
        // Повреждённая чужая часть открыть документ не мешает.
        if let Ok(tree) = package.xml(&relation.target)
            && is_sources(&tree)
        {
            return Ok(Some((relation.target, tree)));
        }
    }
    Ok(None)
}

pub(crate) fn read(package: &Package, main: &str) -> Result<Sources, DocxError> {
    let known = part(package, main)?;
    Ok(known.map(|(_, tree)| parse(&tree)).unwrap_or_default())
}

fn parse(tree: &XmlTree) -> Sources {
    let root = tree.root();
    let mut names = ["SelectedStyle", "StyleName"]
        .iter()
        .filter_map(|name| tree.attribute(root, name))
        .map(|name| name.to_lowercase())
        .filter(|name| !name.trim().is_empty())
        .peekable();
    let style = names.peek().is_some().then(|| {
        let names: String = names.collect();
        if names.contains("gost") || names.contains("гост") {
            SourceStyle::Gost
        } else if names.contains("apa") {
            SourceStyle::Apa
        } else {
            SourceStyle::Other
        }
    });
    let mut items: Vec<Source> = Vec::new();
    for node in tree.children_named(root, SPACE, "Source") {
        let source = source(tree, node);
        // Второй источник с тем же именем Word не использует.
        let is_known = |own: &Source| own.tag.to_lowercase() == source.tag.to_lowercase();
        if !source.tag.is_empty() && !items.iter().any(is_known) {
            items.push(source);
        }
    }
    Sources {
        style,
        items,
        cited_only: tree.attribute(root, "RustOfficeCitedOnly").as_deref() == Some("1"),
    }
}

fn value(tree: &XmlTree, node: NodeId, name: &str) -> String {
    let child = tree.child(node, SPACE, name);
    let text = child.map(|child| tree.text(child)).unwrap_or_default();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn source(tree: &XmlTree, node: NodeId) -> Source {
    let word = value(tree, node, "SourceType");
    let kind = KINDS.iter().find(|(_, name)| *name == word);
    let kind = kind.map_or(SourceKind::Other, |(kind, _)| *kind);
    let mut output = Source {
        tag: value(tree, node, "Tag"),
        kind,
        ..Source::default()
    };
    for field in SourceField::ALL {
        if let Some(name) = element(field, kind) {
            output.set(field, &value(tree, node, name));
        }
    }
    let [year, month, day] = ACCESSED.map(|name| value(tree, node, name));
    let two = |text: &str| text.parse::<u8>().ok().map(|own| format!("{own:02}"));
    let accessed = match (two(&month), two(&day)) {
        (Some(month), Some(day)) if !year.is_empty() => format!("{year}-{month}-{day}"),
        _ => format!("{day} {month} {year}"),
    };
    let accessed = accessed.split_whitespace().collect::<Vec<_>>().join(" ");
    output.set(SourceField::Accessed, &accessed);
    if let Some(author) = author(tree, node) {
        output.authors.group = value(tree, author, "Corporate");
        let list = tree.child(author, SPACE, "NameList");
        let people = list.into_iter();
        let people = people.flat_map(|list| tree.children_named(list, SPACE, "Person"));
        output.authors.people = people
            .map(|person| Person {
                last: value(tree, person, "Last"),
                first: value(tree, person, "First"),
                middle: value(tree, person, "Middle"),
            })
            .filter(|person| *person != Person::default())
            .collect();
        if !output.authors.people.is_empty() {
            output.authors.group.clear();
        }
    }
    output
}

/// Авторы источника. Рядом в `b:Author` лежат редакторы и переводчики.
fn author(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let all = tree.child(node, SPACE, "Author")?;
    tree.child(all, SPACE, "Author")
}

/// Записывает изменившиеся источники. Незнакомые поля остаются.
pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    document: &Document,
) -> Result<(), DocxError> {
    let sources = &document.sources;
    let Some((name, tree)) = part(package, main)? else {
        return match *sources == Sources::default() {
            true => Ok(()),
            false => create(package, main, sources),
        };
    };
    let known = parse(&tree);
    if known == *sources {
        return Ok(());
    }
    let root = tree.root();
    let p = tree.prefix(root).to_owned();
    let mut patch = Patch::new();
    let mut seen: Vec<String> = Vec::new();
    for node in tree.children_named(root, SPACE, "Source") {
        let old = source(&tree, node);
        let tag = old.tag.to_lowercase();
        if tag.is_empty() || seen.contains(&tag) {
            continue;
        }
        seen.push(tag);
        match sources.find(&old.tag) {
            None => patch.delete(tree.span(node)),
            Some(new) if *new != old => {
                patch.replace(tree.span(node), changed(&tree, node, &old, new))
            }
            Some(_) => {}
        }
    }
    let added = sources.items.iter();
    let added = added.filter(|own| !seen.contains(&own.tag.to_lowercase()));
    let added: String = added.map(|own| fresh(&p, own)).collect();
    match tree.inner(root) {
        Some(inner) if !added.is_empty() => patch.insert(inner.end, added),
        None if !added.is_empty() => patch.replace(tree.span(root), expand(&tree, root, &added)),
        _ => {}
    }
    package.patch(&name, patch)?;
    if known.cited_only != sources.cited_only {
        let tree = package.xml(&name)?;
        let root = tree.root();
        let mut patch = Patch::new();
        if let Some(own) = tree
            .attributes(root)
            .into_iter()
            .find(|own| own.local == "RustOfficeCitedOnly" && own.namespace.is_empty())
        {
            patch.delete(own.full_range);
        }
        if sources.cited_only {
            patch.insert(
                tree.open_tag(root).start + 1 + tree.qualified_name(root).len(),
                r#" RustOfficeCitedOnly="1""#,
            );
        }
        package.patch(&name, patch)?;
    }
    if known.style != sources.style
        && let Some(style) = sources.style.and_then(selected)
    {
        let tree = package.xml(&name)?;
        let root = tree.root();
        let mut patch = Patch::new();
        let place = tree.open_tag(root).start + 1 + tree.qualified_name(root).len();
        let mut missing = String::new();
        for (name, value) in style {
            let all = tree.attributes(root);
            if let Some(own) = all.into_iter().find(|own| own.local == name) {
                patch.delete(own.full_range);
            }
            missing.push_str(&format!(" {name}=\"{}\"", escape_attribute(value)));
        }
        patch.insert(place, missing);
        package.patch(&name, patch)?;
    }
    Ok(())
}

/// Названия стиля, по которым его узнаёт Word.
fn selected(style: SourceStyle) -> Option<[(&'static str, &'static str); 2]> {
    let (file, title) = match style {
        SourceStyle::Gost => ("\\GostName.XSL", "ГОСТ — сортировка по именам"),
        SourceStyle::Apa => ("\\APASixthEditionOfficeOnline.xsl", "APA"),
        SourceStyle::Other => return None,
    };
    Some([("SelectedStyle", file), ("StyleName", title)])
}

fn create(package: &mut Package, main: &str, sources: &Sources) -> Result<(), DocxError> {
    let style = sources.style.and_then(selected);
    let style: String = style
        .into_iter()
        .flatten()
        .map(|(name, value)| format!(" {name}=\"{}\"", escape_attribute(value)))
        .collect();
    let items: String = sources.items.iter().map(|own| fresh("b:", own)).collect();
    let filter = if sources.cited_only {
        r#" RustOfficeCitedOnly="1""#
    } else {
        ""
    };
    let xml = format!("{HEADER}<b:Sources{style}{filter} xmlns:b=\"{SPACE}\">{items}</b:Sources>");
    let name = package.free_name("customXml/item", "xml");
    package.add_part(&name, "application/xml", xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/customXml", ns::REL), &name)?;
    let xml = format!(
        "{HEADER}<ds:datastoreItem ds:itemID=\"{ITEM}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{SPACE}\"/></ds:schemaRefs></ds:datastoreItem>"
    );
    let properties = package.free_name("customXml/itemProps", "xml");
    package.add_part(&properties, PROPERTIES, xml.into_bytes())?;
    package.add_relationship(&name, &format!("{}/customXmlProps", ns::REL), &properties)?;
    Ok(())
}

fn tagged(p: &str, name: &str, text: &str) -> String {
    match text.is_empty() {
        true => String::new(),
        false => format!("<{p}{name}>{}</{p}{name}>", escape_text(text)),
    }
}

fn word(kind: SourceKind) -> &'static str {
    let known = KINDS.iter().find(|(own, _)| *own == kind);
    known.map_or("Misc", |(_, name)| name)
}

/// Элементы полей с новыми значениями.
fn elements(source: &Source) -> Vec<(&'static str, String)> {
    let mut output = Vec::new();
    for field in SourceField::ALL {
        if let Some(name) = element(field, source.kind) {
            output.push((name, source.get(field).to_owned()));
        }
    }
    let accessed = source.get(SourceField::Accessed);
    let parts: Vec<&str> = accessed.split('-').collect();
    let parts = match parts.as_slice() {
        [year, month, day] => [*year, *month, *day],
        _ => [accessed, "", ""],
    };
    let parts = ACCESSED.into_iter().zip(parts);
    output.extend(parts.map(|(name, value)| (name, value.to_owned())));
    output
}

fn fresh(p: &str, source: &Source) -> String {
    let authors = match authors(p, &source.authors) {
        own if own.is_empty() => own,
        own => format!("<{p}Author>{own}</{p}Author>"),
    };
    let fields: String = elements(source)
        .iter()
        .map(|(name, text)| tagged(p, name, text))
        .collect();
    format!(
        "<{p}Source>{}{}{authors}{fields}</{p}Source>",
        tagged(p, "Tag", &source.tag),
        tagged(p, "SourceType", word(source.kind)),
    )
}

/// Содержимое внутреннего `b:Author`.
fn authors(p: &str, authors: &Authors) -> String {
    let body = match authors.people.is_empty() {
        true => tagged(p, "Corporate", authors.group.trim()),
        false => {
            let people = authors.people.iter().map(|person| {
                format!(
                    "<{p}Person>{}{}{}</{p}Person>",
                    tagged(p, "Last", person.last.trim()),
                    tagged(p, "Middle", person.middle.trim()),
                    tagged(p, "First", person.first.trim()),
                )
            });
            let people: String = people.collect();
            format!("<{p}NameList>{people}</{p}NameList>")
        }
    };
    match body.is_empty() {
        true => body,
        false => format!("<{p}Author>{body}</{p}Author>"),
    }
}

/// Источник с новыми значениями. Поля, которых модель не знает, остаются.
fn changed(tree: &XmlTree, node: NodeId, old: &Source, new: &Source) -> String {
    let p = tree.prefix(node);
    let (before, after) = (elements(old), elements(new));
    let mut drop: Vec<&str> = Vec::new();
    let mut added = String::new();
    for (name, value) in &before {
        if !after.iter().any(|own| own == &(*name, value.clone())) {
            drop.push(name);
        }
    }
    for (name, value) in &after {
        if !before.iter().any(|own| own == &(*name, value.clone())) {
            drop.push(name);
            added.push_str(&tagged(p, name, value));
        }
    }
    if old.kind != new.kind {
        drop.push("SourceType");
        added.insert_str(0, &tagged(p, "SourceType", word(new.kind)));
    }
    let mut body = String::new();
    let mut has_authors = false;
    for child in tree.elements(node) {
        let is_own = tree.namespace(child) == SPACE;
        let name = tree.local_name(child);
        if is_own && drop.contains(&name) {
            continue;
        }
        if is_own && name == "Author" && !has_authors {
            has_authors = true;
            if old.authors != new.authors {
                // Редакторы и переводчики записаны рядом с авторами.
                let others = tree.elements(child);
                let others = others.filter(|own| !tree.is(*own, SPACE, "Author"));
                let others: String = others.map(|own| tree.raw(own)).collect();
                let all = authors(p, &new.authors) + &others;
                if !all.is_empty() {
                    body.push_str(&format!("<{p}Author>{all}</{p}Author>"));
                }
                continue;
            }
        }
        body.push_str(tree.raw(child));
    }
    if !has_authors && !new.authors.is_empty() {
        let own = authors(p, &new.authors);
        body.push_str(&format!("<{p}Author>{own}</{p}Author>"));
    }
    body.push_str(&added);
    let open = &tree.source()[tree.open_tag(node)];
    let open = open.trim_end_matches("/>").trim_end_matches('>');
    format!("{open}>{body}</{}>", tree.qualified_name(node))
}
