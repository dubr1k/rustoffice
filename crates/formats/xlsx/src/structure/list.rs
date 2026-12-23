//! Состав книги в файле: новые, скопированные, удалённые и переставленные листы.

use std::collections::BTreeMap;

use ro_calc::SheetId;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::{Package, ns};
use ro_sheets::{StructureChange, rewrite_name, rewrite_table_formula};

use super::context::{Context, set, set_text};
use super::drawings;
use crate::XlsxError;
use crate::read::{SheetPart, number};

const WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";

/// Меняет ли запись журнала состав или порядок листов.
pub(super) fn is_list(change: &StructureChange) -> bool {
    matches!(
        change,
        StructureChange::Add { .. }
            | StructureChange::Copy { .. }
            | StructureChange::Delete { .. }
            | StructureChange::Move { .. }
    )
}

/// Повторяет одну такую запись. Ссылки на удалённый лист к этому времени уже
/// обновлены.
pub(super) fn apply(
    package: &mut Package,
    main: &str,
    sheets: &mut Vec<SheetPart>,
    change: &StructureChange,
) -> Result<(), XlsxError> {
    match change {
        StructureChange::Add { sheet, name, index } => {
            let part = free_name(package, "xl/worksheets/sheet1.xml");
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{}\"><sheetData/></worksheet>",
                ns::SHEET
            );
            package.add_part(&part, WORKSHEET, xml.into_bytes())?;
            let own = SheetPart {
                id: *sheet,
                name: name.clone(),
                part,
                is_worksheet: true,
                filter: None,
                rules: Vec::new(),
                validations: Vec::new(),
                print: Default::default(),
                protection: None,
                scenarios: Vec::new(),
                links: Vec::new(),
                comments: Vec::new(),
                pictures: Vec::new(),
                figures: Vec::new(),
                charts: Vec::new(),
                tables: Vec::new(),
                pivots: Vec::new(),
                slicers: Vec::new(),
                rewrite_filter: false,
            };
            insert(package, main, sheets, *index, own)?;
        }
        StructureChange::Copy {
            sheet,
            name,
            index,
            source,
            tables,
        } => {
            let known = sheets.iter().position(|known| known.id == *source);
            let from = known.ok_or_else(|| damaged(main))?;
            let own = SheetPart {
                id: *sheet,
                name: name.clone(),
                ..sheets[from].clone()
            };
            let own = copy(package, own, &sheets[from].name, tables)?;
            let names = local_names(
                &package.xml(main)?,
                from,
                (*sheet, &sheets[from].name),
                name,
            )?;
            let at = insert(package, main, sheets, *index, own)?;
            add_names(package, main, at, &names)?;
        }
        StructureChange::Delete { sheet, .. } => {
            let known = sheets.iter().position(|known| known.id == *sheet);
            let index = known.ok_or_else(|| damaged(main))?;
            remove(package, main, index)?;
            sheets.remove(index);
        }
        StructureChange::Move { sheet, to } => {
            let known = sheets.iter().position(|known| known.id == *sheet);
            let from = known.ok_or_else(|| damaged(main))?;
            let part = sheets.remove(from);
            let to = (*to).min(sheets.len());
            sheets.insert(to, part);
            reorder(package, main, from, to)?;
        }
        _ => {}
    }
    forget_titles(package)
}

fn damaged(part: &str) -> XlsxError {
    XlsxError::NotWorkbook(part.to_owned())
}

/// Свободное имя рядом с образцом: `xl/charts/chart1.xml` даёт `chart7.xml`.
fn free_name(package: &Package, sample: &str) -> String {
    let (stem, extension) = sample.rsplit_once('.').unwrap_or((sample, "xml"));
    let stem = stem.trim_end_matches(|symbol: char| symbol.is_ascii_digit());
    let used: std::collections::HashSet<String> = package
        .part_names()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    (1u32..)
        .map(|number| format!("{stem}{number}.{extension}"))
        .find(|name| !used.contains(&name.to_ascii_lowercase()))
        .unwrap_or_default()
}

fn list(tree: &XmlTree, main: &str) -> Result<NodeId, XlsxError> {
    tree.child(tree.root(), ns::SHEET, "sheets")
        .ok_or_else(|| damaged(main))
}

/// Объявляет лист в книге и возвращает место, на которое он встал.
fn insert(
    package: &mut Package,
    main: &str,
    sheets: &mut Vec<SheetPart>,
    index: usize,
    own: SheetPart,
) -> Result<usize, XlsxError> {
    let relation = package.add_relationship(main, &format!("{}/worksheet", ns::REL), &own.part)?;
    let tree = package.xml(main)?;
    let list = list(&tree, main)?;
    let nodes: Vec<NodeId> = tree.children_named(list, ns::SHEET, "sheet").collect();
    let number = nodes
        .iter()
        .filter_map(|node| number::<u32>(&tree, *node, "sheetId"))
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let xml = format!(
        "<{}sheet xmlns:r=\"{}\" name=\"{}\" sheetId=\"{number}\" r:id=\"{relation}\"/>",
        tree.prefix(list),
        ns::REL,
        escape_attribute(&own.name)
    );
    let index = index.min(nodes.len());
    let at = match nodes.get(index) {
        Some(node) => tree.span(*node).start,
        None => tree.inner(list).ok_or_else(|| damaged(main))?.end,
    };
    let mut patch = Patch::new();
    patch.insert(at, xml);
    renumber(&tree, &mut patch, |old| {
        Some(if old >= index { old + 1 } else { old })
    });
    package.patch(main, patch)?;
    sheets.insert(index.min(sheets.len()), own);
    Ok(index)
}

fn remove(package: &mut Package, main: &str, index: usize) -> Result<(), XlsxError> {
    let tree = package.xml(main)?;
    let list = list(&tree, main)?;
    let mut nodes = tree.children_named(list, ns::SHEET, "sheet");
    let node = nodes.nth(index).ok_or_else(|| damaged(main))?;
    let relation = tree.attribute_ns(node, ns::REL, "id");
    let relation = relation.map(|id| id.into_owned());
    let before = package.reachable()?;
    let mut patch = Patch::new();
    patch.delete(tree.span(node));
    renumber(&tree, &mut patch, |old| match old.cmp(&index) {
        std::cmp::Ordering::Less => Some(old),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(old - 1),
    });
    package.patch(main, patch)?;
    if let Some(id) = relation {
        package.remove_relationship(main, &id)?;
    }
    // Рисунки, таблицы и примечания листа уходят вместе с ним.
    package.sweep(&before)?;
    Ok(())
}

fn reorder(package: &mut Package, main: &str, from: usize, to: usize) -> Result<(), XlsxError> {
    if from == to {
        return Ok(());
    }
    let tree = package.xml(main)?;
    let list = list(&tree, main)?;
    let nodes: Vec<NodeId> = tree.children_named(list, ns::SHEET, "sheet").collect();
    let (Some(node), Some(target)) = (nodes.get(from), nodes.get(to)) else {
        return Err(damaged(main));
    };
    let target = tree.span(*target);
    let mut patch = Patch::new();
    patch.delete(tree.span(*node));
    patch.insert(
        if to > from { target.end } else { target.start },
        tree.raw(*node),
    );
    renumber(&tree, &mut patch, |old| {
        Some(if old == from {
            to
        } else if from < old && old <= to {
            old - 1
        } else if to <= old && old < from {
            old + 1
        } else {
            old
        })
    });
    package.patch(main, patch)?;
    Ok(())
}

/// Имена листов и открытая вкладка записаны номером листа по порядку.
fn renumber(tree: &XmlTree, patch: &mut Patch, place: impl Fn(usize) -> Option<usize>) {
    let root = tree.root();
    if let Some(names) = tree.child(root, ns::SHEET, "definedNames") {
        for node in tree.children_named(names, ns::SHEET, "definedName") {
            let Some(old) = number::<usize>(tree, node, "localSheetId") else {
                continue;
            };
            match place(old) {
                Some(new) => set(tree, node, "localSheetId", &new.to_string(), patch),
                None => patch.delete(tree.span(node)),
            }
        }
    }
    if let Some(views) = tree.child(root, ns::SHEET, "bookViews") {
        for node in tree.children_named(views, ns::SHEET, "workbookView") {
            for name in ["activeTab", "firstSheet"] {
                if let Some(old) = number::<usize>(tree, node, name) {
                    let new = place(old).unwrap_or(0);
                    set(tree, node, name, &new.to_string(), patch);
                }
            }
        }
    }
}

/// Перечень листов в сведениях о файле необязателен. Старый стал неверным.
fn forget_titles(package: &mut Package) -> Result<(), XlsxError> {
    let Some(part) = package.related("", "extended-properties")? else {
        return Ok(());
    };
    if !package.contains(&part) {
        return Ok(());
    }
    let tree = package.xml(&part)?;
    let mut patch = Patch::new();
    for node in tree.elements(tree.root()) {
        if matches!(tree.local_name(node), "TitlesOfParts" | "HeadingPairs") {
            patch.delete(tree.span(node));
        }
    }
    package.patch(&part, patch)?;
    Ok(())
}

/// Имена исходного листа, в том числе область печати, для копии.
fn local_names(
    tree: &XmlTree,
    from: usize,
    home: (SheetId, &str),
    name: &str,
) -> Result<Vec<(String, String)>, XlsxError> {
    let mut output = Vec::new();
    let Some(list) = tree.child(tree.root(), ns::SHEET, "definedNames") else {
        return Ok(output);
    };
    let rename = StructureChange::Rename {
        sheet: home.0,
        from: home.1.to_owned(),
        to: name.to_owned(),
    };
    for node in tree.children_named(list, ns::SHEET, "definedName") {
        if number::<usize>(tree, node, "localSheetId") != Some(from) {
            continue;
        }
        let text = tree.text(node);
        // Непонятные имена блокируют правку структуры ещё при открытии.
        let body = rewrite_name(&text, Some(home), std::slice::from_ref(&rename))
            .unwrap_or_else(|| text.to_string());
        let attributes: String = tree
            .attributes(node)
            .iter()
            .filter(|known| known.local != "localSheetId" && known.namespace.is_empty())
            .map(|known| {
                let value = tree.attribute(node, known.local).unwrap_or_default();
                format!(" {}=\"{}\"", known.local, escape_attribute(&value))
            })
            .collect();
        output.push((attributes, body));
    }
    Ok(output)
}

fn add_names(
    package: &mut Package,
    main: &str,
    index: usize,
    names: &[(String, String)],
) -> Result<(), XlsxError> {
    let tree = package.xml(main)?;
    let list = tree.child(tree.root(), ns::SHEET, "definedNames");
    let Some(list) = list.filter(|_| !names.is_empty()) else {
        return Ok(());
    };
    let prefix = tree.prefix(list);
    let added: String = names
        .iter()
        .map(|(attributes, body)| {
            format!(
                "<{prefix}definedName{attributes} localSheetId=\"{index}\">{}</{prefix}definedName>",
                escape_text(body)
            )
        })
        .collect();
    let end = tree.inner(list).ok_or_else(|| damaged(main))?.end;
    let mut patch = Patch::new();
    patch.insert(end, added);
    package.patch(main, patch)?;
    Ok(())
}

/// Копирует часть листа со всем, что принадлежит только ему.
fn copy(
    package: &mut Package,
    mut own: SheetPart,
    from: &str,
    tables: &[(String, String)],
) -> Result<SheetPart, XlsxError> {
    let mut done = BTreeMap::new();
    own.part = duplicate(package, &own.part, &mut done)?;
    let tree = package.xml(&own.part)?;
    let mut patch = Patch::new();
    for node in tree.descendants(tree.root()) {
        match tree.local_name(node) {
            // Кодовое имя модуля VBA в книге одно.
            "sheetPr" => patch.set_attribute(&tree, node, "codeName", None),
            "sheetView" => patch.set_attribute(&tree, node, "tabSelected", None),
            _ => {}
        }
    }
    let rename = [StructureChange::Rename {
        sheet: own.id,
        from: from.to_owned(),
        to: own.name.clone(),
    }];
    let before = [SheetPart {
        name: from.to_owned(),
        ..own.clone()
    }];
    let context = Context::new(&rename, &before);
    for group in tree.descendants(tree.root()) {
        if tree.local_name(group) != "sparkline" {
            continue;
        }
        for node in tree.elements(group) {
            if tree.local_name(node) == "f" {
                context.text(&tree, node, Some(own.id), &mut patch)?;
            }
        }
    }
    package.patch(&own.part.clone(), patch)?;
    // Диаграммы и надписи копии берут данные с неё самой.
    for (part, patch) in drawings::patches(&context, package, &own)? {
        package.patch(&part, patch)?;
    }
    super::threads::renumber(package, &own.part)?;
    rename_tables(package, &own.part, tables)?;
    Ok(own)
}

/// Часть с новым именем. Рисунки-картинки остаются общими.
fn duplicate(
    package: &mut Package,
    part: &str,
    done: &mut BTreeMap<String, String>,
) -> Result<String, XlsxError> {
    if let Some(known) = done.get(part) {
        return Ok(known.clone());
    }
    let name = free_name(package, part);
    package.duplicate(part, &name)?;
    done.insert(part.to_owned(), name.clone());
    for relationship in package.relationships(part)? {
        let is_shared = ["image", "hyperlink", "printerSettings"]
            .iter()
            .any(|kind| relationship.is_kind(kind));
        if relationship.is_external() || is_shared || !package.contains(&relationship.target) {
            continue;
        }
        let target = duplicate(package, &relationship.target, done)?;
        package.retarget(&name, &relationship.id, &target)?;
    }
    Ok(name)
}

/// Имя и номер таблицы в книге не повторяются.
fn rename_tables(
    package: &mut Package,
    sheet: &str,
    tables: &[(String, String)],
) -> Result<(), XlsxError> {
    let own: Vec<String> = package
        .relationships(sheet)?
        .into_iter()
        .filter(|known| known.is_kind("table") && package.contains(&known.target))
        .map(|known| known.target)
        .collect();
    if own.is_empty() {
        return Ok(());
    }
    let mut last = 0;
    let parts: Vec<String> = package
        .part_names()
        .filter(|name| name.starts_with("xl/tables/") && name.ends_with(".xml"))
        .map(str::to_owned)
        .collect();
    for part in parts.iter().chain(&own) {
        let tree = package.xml(part)?;
        last = last.max(number::<u32>(&tree, tree.root(), "id").unwrap_or(0));
    }
    for part in own {
        last = last.saturating_add(1);
        let tree = package.xml(&part)?;
        let root = tree.root();
        let mut patch = Patch::new();
        set(&tree, root, "id", &last.to_string(), &mut patch);
        for name in ["name", "displayName"] {
            let known = tree.attribute(root, name).unwrap_or_default();
            let renamed = tables.iter().find(|(from, _)| *from == known);
            if let Some((_, to)) = renamed {
                set(&tree, root, name, to, &mut patch);
            }
        }
        for node in tree.descendants(root) {
            let name = tree.local_name(node);
            if matches!(name, "calculatedColumnFormula" | "totalsRowFormula")
                && let Some(text) = rewrite_table_formula(&tree.text(node), tables)
            {
                set_text(&tree, node, &text, &mut patch);
            }
        }
        package.patch(&part, patch)?;
    }
    Ok(())
}
