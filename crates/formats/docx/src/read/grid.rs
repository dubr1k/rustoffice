//! Проверка сетки таблицы перед правкой её строения.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

/// Элементы, при которых ячейки нельзя копировать, удалять и объединять.
const COMPLEX: &[&str] = &[
    "hMerge",
    "gridBefore",
    "gridAfter",
    "cellIns",
    "cellDel",
    "cellMerge",
    "tblGridChange",
    "tblPrChange",
    "tblPrExChange",
    "trPrChange",
    "tcPrChange",
];

/// Участие ячейки в вертикальном объединении.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Merge {
    None,
    Start,
    Continue,
}

/// Ячейка строки и столбцы сетки, которые она занимает.
#[derive(Clone, Copy)]
pub(crate) struct GridCell {
    pub node: NodeId,
    pub column: u32,
    pub columns: u32,
    pub merge: Merge,
}

/// Ячейки одной строки таблицы слева направо.
pub(crate) fn row_cells(tree: &XmlTree, row: NodeId) -> Vec<GridCell> {
    let mut column: u32 = 0;
    let cells = tree.children_named(row, ns::WORD, "tc").map(|node| {
        let property = |name: &str| {
            let properties = tree.child(node, ns::WORD, "tcPr")?;
            tree.child(properties, ns::WORD, name)
        };
        let value = |node: NodeId| tree.attribute_ns(node, ns::WORD, "val");
        let columns = property("gridSpan").and_then(|node| value(node)?.parse::<u32>().ok());
        let merge = match property("vMerge") {
            None => Merge::None,
            Some(node) if value(node).as_deref() == Some("restart") => Merge::Start,
            Some(_) => Merge::Continue,
        };
        let cell = GridCell {
            node,
            column,
            columns: columns.unwrap_or(1).clamp(1, 1000),
            merge,
        };
        column = column.saturating_add(cell.columns);
        cell
    });
    cells.collect()
}

/// Каждая строка целиком закрывает сетку: ширины столбцов можно менять.
pub(super) fn is_even(tree: &XmlTree, rows: &[NodeId], columns: u32) -> bool {
    rows.iter().all(|row| {
        let shift = |name: &str| {
            let properties = tree.child(*row, ns::WORD, "trPr");
            properties.is_some_and(|node| tree.child(node, ns::WORD, name).is_some())
        };
        let cells = row_cells(tree, *row);
        let last = cells.last().map(|cell| cell.column + cell.columns);
        last == Some(columns) && !shift("gridBefore") && !shift("gridAfter")
    })
}

/// Таблица из известных частей, где каждая ячейка занимает прямоугольник.
/// Остальные доступны для правки текста, но не структуры. Таблицы внутри
/// ячеек модель считает отдельно.
pub(super) fn is_regular(tree: &XmlTree, table: NodeId, columns: u32) -> bool {
    let only = |node: NodeId, names: &[&str]| {
        tree.elements(node).all(|child| {
            tree.namespace(child) == ns::WORD && names.contains(&tree.local_name(child))
        })
    };
    let is_plain = |node: NodeId| {
        tree.namespace(node) != ns::WORD
            || !(COMPLEX.contains(&tree.local_name(node))
                // Закладка на столбцы хранит их номера.
                || tree.attribute_ns(node, ns::WORD, "colFirst").is_some())
    };
    let grid = tree.child(table, ns::WORD, "tblGrid");
    let row = |row: NodeId| {
        let properties = tree.child(row, ns::WORD, "trPr");
        only(row, &["tblPrEx", "trPr", "tc"])
            && properties.is_none_or(|node| {
                tree.child(node, ns::WORD, "ins").is_none()
                    && tree.child(node, ns::WORD, "del").is_none()
            })
            && tree.children_named(row, ns::WORD, "tc").all(|cell| {
                only(cell, &["tcPr", "p", "tbl"]) && tree.child(cell, ns::WORD, "p").is_some()
            })
    };
    let rows: Vec<NodeId> = tree.children_named(table, ns::WORD, "tr").collect();
    columns > 0
        && only(
            table,
            &["tblPr", "tblGrid", "tr", "bookmarkStart", "bookmarkEnd"],
        )
        && grid.is_some_and(|grid| {
            tree.children_named(grid, ns::WORD, "gridCol").count() == columns as usize
        })
        && tree
            .descendants(table)
            .filter(|node| *node != table)
            .all(is_plain)
        && rows.iter().all(|node| row(*node))
        && is_even(tree, &rows, columns)
        && are_merges_whole(tree, &rows)
        && !starts_between_rows(tree, table)
}

/// Продолжение стоит под ячейкой такой же ширины и ничего не прячет.
fn are_merges_whole(tree: &XmlTree, rows: &[NodeId]) -> bool {
    let mut open: HashMap<u32, u32> = HashMap::new();
    rows.iter().all(|row| {
        let cells = row_cells(tree, *row);
        let is_whole = cells.iter().all(|cell| {
            cell.merge != Merge::Continue
                || (open.get(&cell.column) == Some(&cell.columns) && is_blank(tree, cell.node))
        });
        let merged = cells.iter().filter(|cell| cell.merge != Merge::None);
        open = merged.map(|cell| (cell.column, cell.columns)).collect();
        is_whole
    })
}

/// В ячейке только пустые абзацы без закладок и исправлений.
fn is_blank(tree: &XmlTree, cell: NodeId) -> bool {
    let mut paragraphs = tree.children_named(cell, ns::WORD, "p");
    tree.child(cell, ns::WORD, "tbl").is_none()
        && paragraphs.all(|paragraph| {
            let mut parts = tree.elements(paragraph);
            parts.all(|part| {
                tree.is(part, ns::WORD, "pPr")
                    && !tree.descendants(part).any(|node| {
                        ["ins", "del", "moveFrom", "moveTo"]
                            .iter()
                            .any(|name| tree.is(node, ns::WORD, name))
                    })
            })
        })
}

/// Закладка начинается между строками, а заканчивается внутри ячейки. Сдвиг
/// этой ячейки вверх перевернул бы её границы.
fn starts_between_rows(tree: &XmlTree, table: NodeId) -> bool {
    let id = |node: NodeId| tree.attribute_ns(node, ns::WORD, "id");
    tree.children_named(table, ns::WORD, "bookmarkStart")
        .any(|start| {
            tree.descendants_named(table, ns::WORD, "bookmarkEnd")
                .any(|end| id(end) == id(start) && tree.parent(end) != Some(table))
        })
}

/// Границы закладок и примечаний, стоящие в разных абзацах: номера абзацев
/// из `paragraphs`. Внутри одной ячейки их порядок не меняется.
pub(super) fn ranges(
    tree: &XmlTree,
    paragraphs: impl Iterator<Item = (usize, NodeId)>,
) -> Vec<(usize, usize)> {
    let mut starts = HashMap::new();
    let mut output = Vec::new();
    for (index, paragraph) in paragraphs {
        for node in tree.descendants(paragraph) {
            let name = tree.local_name(node);
            if tree.namespace(node) != ns::WORD || !crate::write::is_marker(name) {
                continue;
            }
            let Some(id) = tree.attribute_ns(node, ns::WORD, "id") else {
                continue;
            };
            if let Some(kind) = name.strip_suffix("Start") {
                starts.insert((kind.to_owned(), id), index);
            } else if let Some(kind) = name.strip_suffix("End")
                && let Some(start) = starts.remove(&(kind.to_owned(), id))
                && start != index
            {
                output.push((start, index));
            }
        }
    }
    output
}

/// Удаление не затронет исправлений структуры и частей, которых нет в модели.
/// Вложенные таблицы модель считает отдельно.
pub(super) fn is_removable(tree: &XmlTree, table: NodeId) -> bool {
    let is_child_of = |node: NodeId, names: &[&str]| {
        tree.parent(node)
            .is_some_and(|parent| names.iter().any(|name| tree.is(parent, ns::WORD, name)))
    };
    let is_hidden = |cell: NodeId| {
        let merge = tree
            .child(cell, ns::WORD, "tcPr")
            .and_then(|node| tree.child(node, ns::WORD, "vMerge"));
        let continues = merge.is_some_and(|node| {
            tree.attribute_ns(node, ns::WORD, "val").as_deref() != Some("restart")
        });
        // Текст продолжения объединённой ячейки Word не показывает.
        continues && tree.descendants_named(cell, ns::WORD, "r").next().is_some()
    };
    let is_plain = |node: NodeId| {
        if tree.namespace(node) != ns::WORD {
            return true;
        }
        match tree.local_name(node) {
            "sdt" | "customXml" | "altChunk" | "cellIns" | "cellDel" | "cellMerge" => false,
            "ins" | "del" => !is_child_of(node, &["trPr"]),
            // Границы между ячейками некуда перенести.
            name if crate::write::is_marker(name) => !is_child_of(node, &["tbl", "tr", "tc"]),
            "tc" => !is_hidden(node),
            _ => true,
        }
    };
    is_child_of(table, &["body", "hdr", "ftr", "tc"])
        && tree
            .descendants(table)
            .filter(|node| *node != table)
            .all(is_plain)
}
