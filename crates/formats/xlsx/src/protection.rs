//! Защита листа и структуры книги.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_codecs::{Patch, base64};
use ro_opc::ns;
use ro_sheets::{Algorithm, BookProtection, Lock, Owner, SheetProtection, SheetRight};

use crate::read::flag;

const SHEET: &str = "sheetProtection";
const BOOK: &str = "workbookProtection";

/// Атрибуты разрешений и запрещено ли действие, когда атрибута нет.
const RIGHTS: [(SheetRight, &str, bool); 15] = [
    (SheetRight::Objects, "objects", false),
    (SheetRight::Scenarios, "scenarios", false),
    (SheetRight::FormatCells, "formatCells", true),
    (SheetRight::FormatColumns, "formatColumns", true),
    (SheetRight::FormatRows, "formatRows", true),
    (SheetRight::InsertColumns, "insertColumns", true),
    (SheetRight::InsertRows, "insertRows", true),
    (SheetRight::InsertLinks, "insertHyperlinks", true),
    (SheetRight::DeleteColumns, "deleteColumns", true),
    (SheetRight::DeleteRows, "deleteRows", true),
    (SheetRight::SelectLocked, "selectLockedCells", false),
    (SheetRight::Sort, "sort", true),
    (SheetRight::Filter, "autoFilter", true),
    (SheetRight::Pivots, "pivotTables", true),
    (SheetRight::SelectUnlocked, "selectUnlockedCells", false),
];

/// Имена атрибутов пароля: алгоритм, хеш, соль, повторы и короткий ключ.
type Names = [&'static str; 5];

const SHEET_LOCK: Names = [
    "algorithmName",
    "hashValue",
    "saltValue",
    "spinCount",
    "password",
];
const BOOK_LOCK: Names = [
    "workbookAlgorithmName",
    "workbookHashValue",
    "workbookSaltValue",
    "workbookSpinCount",
    "workbookPassword",
];

/// Действующая защита. Выключенная остаётся в файле и не показывается.
pub(crate) fn sheet(tree: &XmlTree) -> Option<SheetProtection> {
    let node = tree.child(tree.root(), ns::SHEET, SHEET)?;
    if flag(tree, node, "sheet") != Some(true) {
        return None;
    }
    let is_free =
        |(_, name, closed): &&(SheetRight, &str, bool)| !flag(tree, node, name).unwrap_or(*closed);
    Some(SheetProtection {
        rights: RIGHTS.iter().filter(is_free).map(|own| own.0).collect(),
        lock: lock(tree, node, SHEET_LOCK),
    })
}

pub(crate) fn book(tree: &XmlTree) -> Option<BookProtection> {
    let node = tree.child(tree.root(), ns::SHEET, BOOK)?;
    let is_on = flag(tree, node, "lockStructure") == Some(true);
    is_on.then(|| BookProtection {
        lock: lock(tree, node, BOOK_LOCK),
    })
}

fn lock(tree: &XmlTree, node: NodeId, names: Names) -> Option<Lock> {
    let get = |name: &str| {
        let value = tree.attribute(node, name);
        value.filter(|value| !value.is_empty())
    };
    let [algorithm, hash, salt, spins, short] = names;
    let known = match get(hash) {
        Some(hash) => {
            let name = get(algorithm).unwrap_or_default();
            let spins = get(spins).map_or(Some(0), |spins| spins.parse().ok());
            let salt = base64::decode(&get(salt).unwrap_or_default());
            let parts = base64::decode(&hash).zip(salt).zip(spins);
            parts.map(|((hash, salt), spins)| (Algorithm::from_name(&name), spins, salt, hash))
        }
        None => {
            let key = get(short)?;
            // Ноль Excel пишет вместо пустого пароля.
            let key = u16::from_str_radix(&key, 16).ok();
            if key == Some(0) {
                return None;
            }
            key.map(|key| (Algorithm::Short, 0, Vec::new(), key.to_be_bytes().to_vec()))
        }
    };
    // Нечитаемый пароль остаётся паролем: снять такую защиту нельзя.
    let (algorithm, spins, salt, hash) =
        known.unwrap_or((Algorithm::Unknown, 0, Vec::new(), Vec::new()));
    Some(Lock {
        owner: Owner::Excel,
        algorithm,
        spins,
        salt,
        hash,
    })
}

fn password(lock: Option<&Lock>, names: Names) -> String {
    let Some(lock) = lock else {
        return String::new();
    };
    let [algorithm, hash, salt, spins, short] = names;
    if let (Algorithm::Short, [high, low]) = (lock.algorithm, lock.hash.as_slice()) {
        return format!(" {short}=\"{high:02X}{low:02X}\"");
    }
    let encoded = |bytes: &[u8]| {
        let mut text = String::new();
        base64::encode(bytes, &mut text);
        text
    };
    format!(
        " {algorithm}=\"{}\" {hash}=\"{}\" {salt}=\"{}\" {spins}=\"{}\"",
        lock.algorithm.name().unwrap_or_default(),
        encoded(&lock.hash),
        encoded(&lock.salt),
        lock.spins,
    )
}

/// Ставит, заменяет или убирает элемент защиты листа.
pub(crate) fn write_sheet(tree: &XmlTree, wanted: Option<&SheetProtection>, patch: &mut Patch) {
    let p = tree.prefix(tree.root());
    let xml = wanted.map(|own| {
        let mut xml = format!("<{p}{SHEET}{}", password(own.lock.as_ref(), SHEET_LOCK));
        xml.push_str(" sheet=\"1\"");
        for (right, name, closed) in RIGHTS {
            let is_closed = !own.rights.contains(&right);
            if is_closed != closed {
                xml.push_str(&format!(" {name}=\"{}\"", u8::from(is_closed)));
            }
        }
        xml + "/>"
    });
    let known = tree.child(tree.root(), ns::SHEET, SHEET);
    let place = || crate::write::after(tree, &["sheetData", "sheetCalcPr"]);
    put(tree, known, xml, place, patch);
}

/// То же для книги. Защита окон и общей книги остаётся как в файле.
pub(crate) fn write_book(tree: &XmlTree, wanted: Option<&BookProtection>, patch: &mut Patch) {
    if book(tree).as_ref() == wanted {
        return;
    }
    let p = tree.prefix(tree.root());
    let node = tree.child(tree.root(), ns::SHEET, BOOK);
    let mut rest = String::new();
    if let Some(node) = node {
        for attribute in tree.attributes(node) {
            if attribute.local != "lockStructure" && !BOOK_LOCK.contains(&attribute.local) {
                rest.push_str(&tree.source()[attribute.full_range]);
            }
        }
    }
    let xml = match wanted {
        Some(own) => {
            let password = password(own.lock.as_ref(), BOOK_LOCK);
            Some(format!("<{p}{BOOK}{password}{rest} lockStructure=\"1\"/>"))
        }
        None if rest.is_empty() => None,
        None => Some(format!("<{p}{BOOK}{rest}/>")),
    };
    let before = ["fileVersion", "fileSharing", "workbookPr"];
    put(
        tree,
        node,
        xml,
        || crate::write::after(tree, &before),
        patch,
    );
}

fn put(
    tree: &XmlTree,
    known: Option<NodeId>,
    xml: Option<String>,
    place: impl Fn() -> usize,
    patch: &mut Patch,
) {
    match (known, xml) {
        (Some(node), Some(xml)) => patch.replace(tree.span(node), xml),
        (Some(node), None) => patch.delete(tree.span(node)),
        (None, Some(xml)) => patch.insert(place(), xml),
        (None, None) => {}
    }
}
