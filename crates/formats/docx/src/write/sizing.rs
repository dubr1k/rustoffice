//! Меняем геометрию в исходных узлах до правок текста и перемещений рисунков.
use super::metrics::update;
use crate::{
    DocxError,
    read::{
        grid::row_cells,
        inline::{EMU, picture_extents},
    },
    source::Source,
};
use ro_codecs::{
    Patch,
    xml::{NodeId, XmlTree},
};
use ro_i18n::Phrase;
use ro_opc::ns::WORD;
use ro_writer::{Document, ObjectKind, Table};
use std::ops::Range;

pub(crate) fn changes(source: &Source, doc: &Document) -> Result<Patch, DocxError> {
    let mut patch = Patch::new();
    for table in &doc.tables {
        let known = table.origin.and_then(|at| source.tables.get(at as usize));
        let Some(known) = known else { continue };
        let old = &known.widths;
        let widths = original_widths(old, table);
        if *old != widths {
            grid(&source.tree, known.node, old, &widths, &mut patch)?;
        }
    }
    for object in doc
        .paragraphs()
        .iter()
        .flat_map(|p| p.content.objects())
        .filter(|o| o.kind.is_framed())
    {
        if let Some(original) = object.origin.and_then(|i| source.objects.get(i as usize)) {
            // Запас вокруг повёрнутой рамки стоит перед обтеканием.
            let size = object.size.unwrap_or_default();
            let is_resized = object.size != original.size;
            if object.kind == ObjectKind::Image {
                crate::turning::patch(
                    &source.tree,
                    original.node,
                    (object.look, size),
                    is_resized,
                    &mut patch,
                )
                .ok_or_else(unsupported_picture)?;
            }
            if let Some(mode) = object.image_wrap {
                crate::wrapping::patch(&source.tree, original.node, mode, &mut patch)?;
            }
            if is_resized && let Some(size) = object.size {
                picture(&source.tree, original.node, size, &mut patch)?;
            }
        }
    }
    Ok(patch)
}

/// Новые ширины исходных столбцов в исходном порядке. Добавленные и удалённые
/// столбцы записывает `tables`.
fn original_widths(old: &[u32], table: &Table) -> Vec<u32> {
    let mut widths = old.to_vec();
    for (line, width) in table.column_lines.iter().zip(&table.widths) {
        if let Some(known) = line.origin.and_then(|at| widths.get_mut(at as usize)) {
            *known = *width;
        }
    }
    widths
}

fn grid(
    tree: &XmlTree,
    node: NodeId,
    old: &[u32],
    widths: &[u32],
    patch: &mut Patch,
) -> Result<(), DocxError> {
    let unsupported =
        || DocxError::Unsupported(Phrase::new("сложная сетка таблицы", "complex table grid"));
    let grid = tree.child(node, WORD, "tblGrid").ok_or_else(unsupported)?;
    let rows: Vec<_> = tree.children_named(node, WORD, "tr").collect();
    let mut set = |n: NodeId, columns: Range<usize>, cell: bool| {
        let width: u32 = widths[columns.clone()].iter().sum();
        // Точная ширина рядом с долями таблицы дала бы Word разные единицы.
        let is_share = cell && tree.attribute_ns(n, WORD, "type").as_deref() == Some("pct");
        if width == old[columns].iter().sum() && !is_share {
            return;
        }
        let mut attrs = vec![("w", Some(width.to_string()))];
        if cell {
            attrs.push(("type", Some("dxa".into())))
        }
        patch.replace(
            tree.span(n),
            update(tree, Some(n), tree.local_name(n), &attrs),
        );
    };
    for (i, col) in tree.children_named(grid, WORD, "gridCol").enumerate() {
        set(col, i..i + 1, false)
    }
    for row in rows {
        let cells = row_cells(tree, row);
        let last = cells.last().map(|cell| cell.column + cell.columns);
        if last != Some(widths.len() as u32) {
            return Err(unsupported());
        }
        for cell in cells {
            if let Some(w) = tree
                .child(cell.node, WORD, "tcPr")
                .and_then(|p| tree.child(p, WORD, "tcW"))
            {
                let first = cell.column as usize;
                set(w, first..first + cell.columns as usize, true)
            }
        }
    }
    Ok(())
}

fn unsupported_picture() -> DocxError {
    DocxError::Unsupported(Phrase::new(
        "сложное расположение рисунка",
        "complex picture positioning",
    ))
}

fn picture(
    tree: &XmlTree,
    node: NodeId,
    (w, h): (f32, f32),
    patch: &mut Patch,
) -> Result<(), DocxError> {
    for n in picture_extents(tree, node).ok_or_else(unsupported_picture)? {
        for (key, value) in [("cx", w), ("cy", h)] {
            let attrs = tree.attributes(n);
            let attr = attrs
                .iter()
                .find(|a| a.namespace.is_empty() && a.local == key)
                .ok_or_else(unsupported_picture)?;
            patch.replace(
                attr.value_range.clone(),
                ((value * EMU).round() as u32).to_string(),
            );
        }
    }
    Ok(())
}
