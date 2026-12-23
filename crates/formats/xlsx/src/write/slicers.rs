//! Запись срезов: место на листе, вид кнопок и общий отбор книги.

use std::collections::{BTreeMap, HashMap};

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_sheets::{PivotId, PivotTable, SharedItems, Slicer, Workbook};

use super::drawing::{RELATIONS, emu, place, replace_place};
use super::parts::{HEAD, append, free_part};
use super::pivots::stored;
use crate::read::drawing::SHEET_DRAWING;
use crate::read::number;
use crate::read::pivots::{cache_fields, parts};
use crate::read::slicers::{DRAWN, SlicerCache, X14, caches, tabs};
use crate::text::escape_marks;
use crate::{XlsxError, XlsxFile};

const LINKS: &str = "http://schemas.microsoft.com/office/2007/relationships";
const BUTTONS: &str = "application/vnd.ms-excel.slicer+xml";
const CACHE: &str = "application/vnd.ms-excel.slicerCache+xml";
/// Расширения со списками срезов листа, отборов книги и номером копии данных.
const SHEET_LIST: &str = "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}";
const BOOK_LIST: &str = "{BBE1A952-AA13-448e-AADC-164F8A28A991}";
const PIVOT_CACHE: &str = "{725AE2AE-9491-48be-B2B4-4EB974FC3084}";

fn title(text: &str) -> String {
    escape_attribute(&escape_marks(text))
}

pub(super) fn is_same(a: &[Slicer], b: &[Slicer]) -> bool {
    let is_pair = |(a, b): (&Slicer, &Slicer)| a.origin == b.origin && looks_same(a, b);
    a.len() == b.len() && a.iter().zip(b).all(is_pair)
}

/// Совпадает ли записанный срез с задуманным. Внутренние номера не
/// сравниваются.
pub(super) fn looks_same(a: &Slicer, b: &Slicer) -> bool {
    let plain = |own: &Slicer| Slicer {
        id: Default::default(),
        pivots: vec![PivotId::default(); own.pivots.len()],
        origin: None,
        ..own.clone()
    };
    plain(a) == plain(b)
}

/// Переносит и убирает прежние срезы в рисунке листа.
pub(super) fn change(
    (drawing, nodes): (&XmlTree, &[NodeId]),
    [known, wanted]: [&[Slicer]; 2],
    patch: &mut Patch,
) {
    for old in known {
        let Some(node) = old.origin.and_then(|at| nodes.get(at)).copied() else {
            continue;
        };
        match wanted.iter().find(|new| new.origin == old.origin) {
            None => patch.delete(drawing.span(node)),
            Some(new) if new.anchor != old.anchor => {
                replace_place(drawing, node, &new.anchor, new.placement, patch);
            }
            Some(_) => {}
        }
    }
}

/// Привязка нового среза. Прежние версии Excel увидят вместо него подпись.
pub(super) fn add(new: &Slicer, id: u32) -> String {
    let (name, kind, place) = place("xdr:", &new.anchor, new.placement);
    let (title, a) = (title(&new.name), ns::DRAWING);
    format!(
        "<xdr:{name} xmlns:xdr=\"{SHEET_DRAWING}\" xmlns:a=\"{a}\"{kind}>{place}\
         <mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
         <mc:Choice xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" Requires=\"a14\">\
         <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{title}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
         <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
         <a:graphic><a:graphicData uri=\"{DRAWN}\"><sle:slicer xmlns:sle=\"{DRAWN}\" name=\"{title}\"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice>\
         <mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr><a:spLocks noTextEdit=\"1\"/></xdr:cNvSpPr></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1828800\" cy=\"2377440\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:prstClr val=\"white\"/></a:solidFill><a:ln w=\"1\"><a:solidFill><a:prstClr val=\"green\"/></a:solidFill></a:ln></xdr:spPr>\
         <xdr:txBody><a:bodyPr vertOverflow=\"clip\" horzOverflow=\"clip\"/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\" sz=\"1100\"/><a:t>{title}</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback>\
         </mc:AlternateContent><xdr:clientData/></xdr:{name}>"
    )
}

/// Дописывает запись в список расширения, а без него создаёт расширение.
fn enlist(
    package: &mut Package,
    part: &str,
    (uri, list): (&str, &str),
    entry: &str,
) -> Result<(), XlsxError> {
    let tree = package.xml(part)?;
    let root = tree.root();
    let mut patch = Patch::new();
    let known = tree.descendants_named(root, X14, list).next();
    if let Some(known) = known {
        append(&tree, known, entry, &mut patch);
    } else {
        let p = tree.prefix(root);
        let xml = format!(
            "<{p}ext xmlns:x14=\"{X14}\" uri=\"{uri}\"><x14:{list}>{entry}</x14:{list}></{p}ext>"
        );
        match tree.child(root, ns::SHEET, "extLst") {
            Some(all) => append(&tree, all, &xml, &mut patch),
            // Расширения по схеме стоят последними.
            None => append(
                &tree,
                root,
                &format!("<{p}extLst>{xml}</{p}extLst>"),
                &mut patch,
            ),
        }
    }
    package.patch(part, patch)?;
    Ok(())
}

/// Убирает из списка расширения записи с этими отношениями.
fn delist(package: &mut Package, part: &str, list: &str, gone: &[String]) -> Result<(), XlsxError> {
    let tree = package.xml(part)?;
    let mut patch = Patch::new();
    for own in tree.descendants_named(tree.root(), X14, list) {
        let is_gone = |node: &NodeId| {
            let id = tree.attribute_ns(*node, ns::REL, "id");
            id.is_some_and(|id| gone.iter().any(|gone| *gone == id))
        };
        let nodes: Vec<NodeId> = tree.elements(own).collect();
        if !nodes.iter().all(is_gone) {
            let nodes = nodes.into_iter().filter(is_gone);
            nodes.for_each(|node| patch.delete(tree.span(node)));
            continue;
        }
        // Пустые оболочки Excel не оставляет.
        let holder = tree.parent(own).unwrap_or(own);
        let outer = tree.parent(holder).filter(|outer| {
            tree.local_name(*outer) == "extLst" && tree.elements(*outer).nth(1).is_none()
        });
        patch.delete(tree.span(outer.unwrap_or(holder)));
    }
    package.patch(part, patch)?;
    Ok(())
}

fn button(p: &str, own: &Slicer) -> String {
    let mut output = format!(
        "<{p}slicer name=\"{}\" cache=\"{}\" caption=\"{}\"",
        title(&own.name),
        title(&own.cache),
        title(&own.caption)
    );
    if own.columns != 1 {
        output.push_str(&format!(" columnCount=\"{}\"", own.columns));
    }
    if !own.has_header {
        output.push_str(" showCaption=\"0\"");
    }
    if let Some(style) = &own.style {
        output.push_str(&format!(" style=\"{}\"", title(style)));
    }
    output + &format!(" rowHeight=\"{}\"/>", emu(own.row_height))
}

/// Описания кнопок одного листа.
pub(super) fn write(
    package: &mut Package,
    sheet: &str,
    [known, wanted]: [&[Slicer]; 2],
) -> Result<(), XlsxError> {
    let mut fresh: Vec<&Slicer> = wanted.iter().filter(|own| own.origin.is_none()).collect();
    let is_looked = |old: &Slicer| {
        let new = wanted.iter().find(|new| new.origin == old.origin);
        new.is_some_and(|new| button("", new) == button("", old))
    };
    if fresh.is_empty() && known.iter().all(is_looked) {
        return Ok(());
    }
    let before = package.reachable()?;
    let mut gone = Vec::new();
    for link in package.relationships(sheet)? {
        if !link.is_kind("slicer") || !package.contains(&link.target) {
            continue;
        }
        let tree = package.xml(&link.target)?;
        let mut patch = Patch::new();
        let nodes: Vec<NodeId> = tree.children_named(tree.root(), X14, "slicer").collect();
        let mut left = nodes.len();
        let mut is_own = false;
        for node in nodes {
            let name = tree.attribute(node, "name").unwrap_or_default();
            let name = crate::text::decode(&name);
            let Some(old) = known.iter().find(|old| old.name == name) else {
                continue;
            };
            is_own = true;
            let Some(new) = wanted.iter().find(|new| new.origin == old.origin) else {
                patch.delete(tree.span(node));
                left -= 1;
                continue;
            };
            let caption = escape_marks(&new.caption);
            let columns = (new.columns != 1).then(|| new.columns.to_string());
            let style = new.style.as_deref().map(escape_marks);
            for (name, value) in [
                ("caption", Some(caption.as_str())),
                ("columnCount", columns.as_deref()),
                ("showCaption", (!new.has_header).then_some("0")),
                ("style", style.as_deref()),
            ] {
                patch.set_attribute(&tree, node, name, value);
            }
        }
        if is_own && !fresh.is_empty() {
            let p = tree.prefix(tree.root());
            let added: String = fresh.drain(..).map(|own| button(p, own)).collect();
            append(&tree, tree.root(), &added, &mut patch);
            left += 1;
        }
        if left == 0 {
            package.remove_relationship(sheet, &link.id)?;
            gone.push(link.id);
        } else {
            package.patch(&link.target, patch)?;
        }
    }
    if !gone.is_empty() {
        delist(package, sheet, "slicerList", &gone)?;
    }
    if !fresh.is_empty() {
        let part = free_part(package, "xl/slicers/slicer", "xml");
        let body: String = fresh.iter().map(|own| button("", own)).collect();
        let xml = format!("{HEAD}<slicers xmlns=\"{X14}\">{body}</slicers>");
        package.add_part(&part, BUTTONS, xml.into_bytes())?;
        let id = package.add_relationship(sheet, &format!("{LINKS}/slicer"), &part)?;
        let entry =
            format!("<x14:slicer xmlns:x14=\"{X14}\" xmlns:r=\"{RELATIONS}\" r:id=\"{id}\"/>");
        enlist(package, sheet, (SHEET_LIST, "slicerList"), &entry)?;
    }
    package.sweep(&before)?;
    Ok(())
}

/// Отборы файла, все срезы которых удалены.
pub(super) fn dead(file: &XlsxFile, workbook: &Workbook) -> Result<Vec<SlicerCache>, XlsxError> {
    let known = caches(&file.package, &file.main)?.into_iter();
    let was_shown = |cache: &SlicerCache| {
        let mut all = file.sheets.iter().flat_map(|sheet| &sheet.slicers);
        all.any(|own| own.cache == cache.name)
    };
    let is_shown = |cache: &SlicerCache| workbook.slicers().any(|(_, own)| own.cache == cache.name);
    Ok(known
        .filter(|cache| was_shown(cache) && !is_shown(cache))
        .collect())
}

/// Сводная, её лист в файле и номер листа.
struct Linked<'a> {
    pivot: &'a PivotTable,
    sheet: &'a str,
    tab: u32,
}

/// Общие отборы книги. Сводные к этому времени уже записаны.
pub(super) fn write_caches(
    file: &XlsxFile,
    workbook: &Workbook,
    package: &mut Package,
) -> Result<(), XlsxError> {
    let known = caches(&file.package, &file.main)?;
    let mut wanted: BTreeMap<&str, (&str, Vec<PivotId>)> = BTreeMap::new();
    for (_, own) in workbook.slicers() {
        wanted.insert(&own.cache, (&own.field, own.pivots.clone()));
    }
    if known.is_empty() && wanted.is_empty() {
        return Ok(());
    }
    let date_1904 = workbook.book.settings.date_1904;
    let before = package.reachable()?;
    let gone = dead(file, workbook)?;
    for cache in &gone {
        package.remove_relationship(&file.main, &cache.relation)?;
    }
    if !gone.is_empty() {
        let ids: Vec<String> = gone.iter().map(|cache| cache.relation.clone()).collect();
        delist(package, &file.main, "slicerCaches", &ids)?;
        package.sweep(&before)?;
    }
    let tabs = tabs(&package.xml(&file.main)?);
    let linked = |id: PivotId| {
        let (home, pivot) = workbook.pivot(id)?;
        let index = file.sheets.iter().position(|sheet| sheet.id == home)?;
        Some(Linked {
            pivot,
            sheet: &file.sheets[index].part,
            tab: (*tabs.get(index)?)?,
        })
    };
    let old_tabs = self::tabs(&file.package.xml(&file.main)?);
    for cache in &known {
        if !cache.is_plain || gone.iter().any(|gone| gone.name == cache.name) {
            continue;
        }
        let pivots: Vec<Linked<'_>> = match wanted.remove(cache.name.as_str()) {
            Some((_, pivots)) => pivots.into_iter().filter_map(linked).collect(),
            // Срез не показан, но его сводные могли измениться.
            None => {
                let renewed = cache.pivots.iter().filter_map(|(tab, name)| {
                    let index = old_tabs.iter().position(|own| *own == Some(*tab))?;
                    let sheet = file.sheets.get(index)?;
                    let old = sheet.pivots.iter().find(|own| own.name == *name)?;
                    let mut new = workbook.layout(sheet.id)?.pivots.iter();
                    linked(new.find(|new| new.origin == old.origin)?.id)
                });
                renewed.collect()
            }
        };
        update(package, cache, &pivots, date_1904)?;
    }
    for (name, (field, pivots)) in wanted {
        let pivots: Vec<Linked<'_>> = pivots.into_iter().filter_map(linked).collect();
        let Some((id, items)) = data(package, field, &pivots, date_1904)? else {
            continue;
        };
        let part = free_part(package, "xl/slicerCaches/slicerCache", "xml");
        let xml = format!(
            "{HEAD}<slicerCacheDefinition xmlns=\"{X14}\" name=\"{}\" sourceName=\"{}\">{}<data><tabular pivotCacheId=\"{id}\">{}</tabular></data></slicerCacheDefinition>",
            title(name),
            title(field),
            tables("", &pivots),
            list("", &items),
        );
        package.add_part(&part, CACHE, xml.into_bytes())?;
        let kind = format!("{LINKS}/slicerCache");
        let id = package.add_relationship(&file.main, &kind, &part)?;
        let entry =
            format!("<x14:slicerCache xmlns:x14=\"{X14}\" xmlns:r=\"{RELATIONS}\" r:id=\"{id}\"/>");
        enlist(package, &file.main, (BOOK_LIST, "slicerCaches"), &entry)?;
    }
    Ok(())
}

fn tables(p: &str, pivots: &[Linked<'_>]) -> String {
    let pivots = pivots.iter().map(|own| {
        let name = title(&own.pivot.name);
        format!("<{p}pivotTable tabId=\"{}\" name=\"{name}\"/>", own.tab)
    });
    let pivots: String = pivots.collect();
    format!("<{p}pivotTables>{pivots}</{p}pivotTables>")
}

/// Номер значения в копии данных, выбрано ли оно и пусто ли.
type State = (usize, (bool, bool));

fn list(p: &str, items: &[State]) -> String {
    let entries = items.iter().map(|(place, (is_on, is_empty))| {
        let on = if *is_on { " s=\"1\"" } else { "" };
        let empty = if *is_empty { " nd=\"1\"" } else { "" };
        format!("<{p}i x=\"{place}\"{on}{empty}/>")
    });
    let entries: String = entries.collect();
    format!("<{p}items count=\"{}\">{entries}</{p}items>", items.len())
}

fn update(
    package: &mut Package,
    cache: &SlicerCache,
    pivots: &[Linked<'_>],
    date_1904: bool,
) -> Result<(), XlsxError> {
    let Some((id, items)) = data(package, &cache.field, pivots, date_1904)? else {
        return Ok(());
    };
    let names = pivots.iter().map(|own| (own.tab, own.pivot.name.clone()));
    let is_listed = names.eq(cache.pivots.iter().cloned());
    let states: HashMap<_, _> = items.iter().copied().collect();
    if is_listed && states == cache.items {
        return Ok(());
    }
    let tree = package.xml(&cache.part)?;
    let root = tree.root();
    let p = tree.prefix(root);
    let mut patch = Patch::new();
    if let Some(node) = tree.child(root, X14, "pivotTables") {
        patch.replace(tree.span(node), tables(p, pivots));
    }
    let table = tree.path(root, X14, &["data", "tabular"]);
    if let Some(table) = table {
        patch.set_attribute(&tree, table, "pivotCacheId", Some(&id.to_string()));
        match tree.child(table, X14, "items") {
            Some(node) => patch.replace(tree.span(node), list(p, &items)),
            None => append(&tree, table, &list(p, &items), &mut patch),
        }
    }
    package.patch(&cache.part, patch)?;
    Ok(())
}

/// Номер копии данных и состояние значений поля в порядке показа.
fn data(
    package: &mut Package,
    field: &str,
    pivots: &[Linked<'_>],
    date_1904: bool,
) -> Result<Option<(u32, Vec<State>)>, XlsxError> {
    let Some(first) = pivots.first() else {
        return Ok(None);
    };
    let mut found = None;
    for (_, part) in parts(package, first.sheet)? {
        let tree = package.xml(&part)?;
        let name = tree.attribute(tree.root(), "name").unwrap_or_default();
        if crate::text::decode(&name) == first.pivot.name {
            found = package.related(&part, "pivotCacheDefinition")?;
        }
    }
    let Some(part) = found.filter(|part| package.contains(part)) else {
        return Ok(None);
    };
    let name = field.to_lowercase();
    let mut fields = first.pivot.fields.iter();
    let Some(index) = fields.position(|own| own.name.to_lowercase() == name) else {
        return Ok(None);
    };
    let own = &first.pivot.fields[index];
    let values = own.items.iter();
    let values: Vec<_> = values
        .map(|item| stored(&item.value, own.is_date))
        .collect();
    let places = SharedItems::new(&values);
    let shared = cache_fields(&package.xml(&part)?, date_1904);
    let shared = shared.get(index).map_or(&[][..], |field| &field.items);
    let mut states: Vec<(usize, State)> = shared
        .iter()
        .enumerate()
        .filter_map(|(place, value)| {
            let at = places.place(value)?;
            let item = own.items.get(at)?;
            Some((at, (place, (!item.is_hidden, item.is_empty))))
        })
        .collect();
    states.sort_by_key(|(at, _)| *at);
    let states = states.into_iter().map(|(_, state)| state).collect();
    Ok(Some((cache_id(package, &part)?, states)))
}

/// Номер, по которому срез находит копию данных. Без него он записывается.
fn cache_id(package: &mut Package, part: &str) -> Result<u32, XlsxError> {
    let read = |tree: &XmlTree| {
        let mut nodes = tree.descendants_named(tree.root(), X14, "pivotCacheDefinition");
        nodes.find_map(|node| number::<u32>(tree, node, "pivotCacheId"))
    };
    let tree = package.xml(part)?;
    if let Some(id) = read(&tree) {
        return Ok(id);
    }
    let mut last = 0;
    let is_cache = |name: &&str| name.starts_with("xl/pivotCache/pivotCacheDefinition");
    for name in package.part_names().filter(is_cache) {
        last = read(&package.xml(name)?).map_or(last, |id| id.max(last));
    }
    let id = last.saturating_add(1);
    let mut patch = Patch::new();
    let (root, p) = (tree.root(), tree.prefix(tree.root()));
    let xml = format!(
        "<{p}ext uri=\"{PIVOT_CACHE}\" xmlns:x14=\"{X14}\"><x14:pivotCacheDefinition pivotCacheId=\"{id}\"/></{p}ext>"
    );
    // Расширение без номера бывает у копии данных куба.
    match tree
        .descendants_named(root, X14, "pivotCacheDefinition")
        .next()
    {
        Some(node) => {
            patch.set_attribute(&tree, node, "pivotCacheId", Some(&id.to_string()));
        }
        None => match tree.child(root, ns::SHEET, "extLst") {
            Some(all) => append(&tree, all, &xml, &mut patch),
            None => {
                let xml = format!("<{p}extLst>{xml}</{p}extLst>");
                append(&tree, root, &xml, &mut patch);
            }
        },
    }
    package.patch(part, patch)?;
    Ok(id)
}
