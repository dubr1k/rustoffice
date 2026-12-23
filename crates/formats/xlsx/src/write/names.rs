//! Имена книги.

use ro_calc::{DefinedName, Formula, FormulaKind, SheetId};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::ns;
use ro_sheets::Workbook;

use super::after;
use crate::XlsxFile;
use crate::read::number;

pub(super) fn write(file: &XlsxFile, workbook: &Workbook, tree: &XmlTree, patch: &mut Patch) {
    let same = |a: &DefinedName, b: &DefinedName| {
        a.scope == b.scope && a.name.to_lowercase() == b.name.to_lowercase()
    };
    let current = workbook.book.names();
    let prefix = tree.prefix(tree.root());
    let list = tree.child(tree.root(), ns::SHEET, "definedNames");
    let mut added = String::new();
    super::filter::write_names(file, workbook, tree, patch, &mut added);
    super::print::write_names(file, workbook, tree, patch, &mut added);
    for name in current {
        match file.names.iter().find(|known| same(known, name)) {
            Some(known) if known.source == name.source => {}
            Some(_) => {
                if let Some(node) = find(file, tree, name)
                    && let Some(inner) = tree.inner(node)
                {
                    patch.replace(inner, body(name));
                }
            }
            None => {
                let scope = name.scope.and_then(|scope| index(file, scope));
                let scope = scope.map_or(String::new(), |at| format!(" localSheetId=\"{at}\""));
                let title = escape_attribute(&name.name);
                let text = body(name);
                added.push_str(&format!(
                    "<{prefix}definedName name=\"{title}\"{scope}>{text}</{prefix}definedName>"
                ));
            }
        }
    }
    for known in &file.names {
        if !current.iter().any(|name| same(known, name))
            && let Some(node) = find(file, tree, known)
        {
            patch.delete(tree.span(node));
        }
    }
    if added.is_empty() {
        return;
    }
    match list {
        Some(node) => {
            if let Some(inner) = tree.inner(node) {
                patch.insert(inner.end, added);
            } else {
                let name = tree.qualified_name(node);
                let end = tree.span(node).end;
                patch.replace(end - 2..end, format!(">{added}</{name}>"));
            }
        }
        None => patch.insert(
            after(tree, &["sheets", "functionGroups", "externalReferences"]),
            format!("<{prefix}definedNames>{added}</{prefix}definedNames>"),
        ),
    }
}

fn body(name: &DefinedName) -> String {
    let formula = Formula::from_expr((*name.expr).clone(), FormulaKind::Dynamic);
    escape_text(&formula.for_file())
}

fn index(file: &XlsxFile, sheet: SheetId) -> Option<usize> {
    file.sheets.iter().position(|known| known.id == sheet)
}

fn find(file: &XlsxFile, tree: &XmlTree, name: &DefinedName) -> Option<NodeId> {
    let list = tree.child(tree.root(), ns::SHEET, "definedNames")?;
    let scope = name.scope.and_then(|scope| index(file, scope));
    tree.children_named(list, ns::SHEET, "definedName")
        .find(|node| {
            let title = tree.attribute(*node, "name");
            title.is_some_and(|title| title.to_lowercase() == name.name.to_lowercase())
                && number::<usize>(tree, *node, "localSheetId") == scope
        })
}
