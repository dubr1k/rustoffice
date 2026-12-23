//! Имена людей и пути к папкам, которые Office хранит вне свойств.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{OpcError, Package};

/// По этим словам видно, что часть стоит разбирать.
const MARKS: [&str; 5] = [
    "absPath",
    "userName",
    "refreshedBy",
    "customWorkbookView",
    "PrChange",
];
/// Кем подписано то, автор чего убран.
const NOBODY: &str = "Author";

/// Убирает имена автора и редакторов. Вызывается, когда удалены все сведения о
/// файле.
pub(crate) fn forget(package: &mut Package) -> Result<(), OpcError> {
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    for name in names.iter().filter(|name| name.ends_with(".xml")) {
        let bytes = package.part(name)?;
        let has = |mark: &&str| bytes.windows(mark.len()).any(|own| own == mark.as_bytes());
        if !MARKS.iter().any(has) {
            continue;
        }
        // Повреждённая часть остаётся как есть.
        let Ok(tree) = package.xml(name) else {
            continue;
        };
        let patch = names_in(&tree);
        if !patch.is_empty() {
            package.patch(name, patch)?;
        }
    }
    let Ok(main) = package.main_part() else {
        return Ok(());
    };
    // Часть примечаний без записей ещё не значит, что они есть.
    let has_comments = names.iter().any(|name| {
        let bytes = package.part(name).unwrap_or_default();
        name.to_lowercase().contains("comments/") && bytes.windows(9).any(|own| own == b"authorId=")
    });
    let before = package.reachable()?;
    for kind in [
        "changesInfo",
        "revisionInfo",
        // Журнал общей книги Excel: имена и прежние значения ячеек.
        "revisionHeaders",
        "usernames",
        "commentAuthors",
        "authors",
    ] {
        if has_comments && kind.ends_with("uthors") {
            continue;
        }
        if let Some(name) = package.related(&main, kind)?
            && package.contains(&name)
        {
            package.remove_part(&main, &name)?;
        }
    }
    package.sweep(&before)?;
    Ok(())
}

fn names_in(tree: &XmlTree) -> Patch {
    let mut patch = Patch::new();
    let mut views = 0;
    let root = tree.root();
    for node in std::iter::once(root).chain(tree.descendants(root)) {
        match tree.local_name(node) {
            // Папка, из которой книгу сохранили последний раз.
            "absPath" => patch.delete(tree.span(wrapped(tree, node))),
            "fileSharing" => patch.set_attribute(tree, node, "userName", None),
            "pivotCacheDefinition" => patch.set_attribute(tree, node, "refreshedBy", None),
            // Личный вид книги назван именем владельца.
            "customWorkbookView" => {
                views += 1;
                patch.set_attribute(tree, node, "name", Some(&format!("View {views}")));
            }
            name if name.ends_with("PrChange") => {
                let inner = tree.descendants(node);
                let inner = inner.filter(|own| !tree.local_name(*own).ends_with("PrChange"));
                let owners = std::iter::once(node).chain(inner);
                let owners = owners.flat_map(|own| tree.attributes(own));
                for own in owners.filter(|own| own.local == "author") {
                    patch.replace(own.value_range, NOBODY);
                }
            }
            _ => {}
        }
    }
    patch
}

/// Обёртка совместимости вокруг элемента вместе с ним.
fn wrapped(tree: &XmlTree, node: NodeId) -> NodeId {
    let mut own = node;
    while let Some(parent) = tree.parent(own) {
        if !matches!(tree.local_name(parent), "Choice" | "AlternateContent") {
            break;
        }
        own = parent;
    }
    own
}
