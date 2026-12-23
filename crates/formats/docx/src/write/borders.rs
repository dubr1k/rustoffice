//! Границы всей таблицы. Сохраняем у каждой стороны её толщину и цвет.
use super::{edits::Edits, metrics::update};
use crate::{DocxError, read::borders};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::ns::WORD;
use ro_writer::{BorderSide, Table, TableBorders};

fn color(style: ro_writer::BorderStyle) -> String {
    style
        .color
        .map(|[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"))
        .unwrap_or_else(|| "auto".to_owned())
}

pub(super) fn lines(p: &str, table: &Table) -> String {
    borders::SIDES
        .into_iter()
        .zip(BorderSide::ALL)
        .map(|(side, key)| {
            let value = if table.borders.side(key) == Some(false) {
                "nil"
            } else {
                "single"
            };
            let style = table.border_styles[key as usize];
            let width = style.eighths;
            let rgb = color(style);
            format!("<{p}{side} {p}val=\"{value}\" {p}sz=\"{width}\" {p}space=\"0\" {p}color=\"{rgb}\"/>")
        })
        .collect()
}

pub(super) fn write(
    tree: &XmlTree,
    node: NodeId,
    table: &Table,
    edits: &mut Edits,
) -> Result<(), DocxError> {
    let original = borders::read(tree, node);
    let styles = borders::styles(tree, node);
    if table.borders == original && table.border_styles == styles {
        return Ok(());
    }
    let unsupported = || {
        DocxError::Unsupported(Phrase::new(
            "Особые границы таблицы защищены",
            "Custom table borders are protected",
        ))
    };
    if !table.can_set_borders() || original == TableBorders::Custom {
        return Err(unsupported());
    }
    if table.borders == TableBorders::Inherited {
        return Err(unsupported());
    }
    if let Some(group) = tree.path(node, WORD, &["tblPr", "tblBorders"]) {
        for (name, key) in borders::SIDES.into_iter().zip(BorderSide::ALL) {
            let visible = table.borders.side(key).ok_or_else(unsupported)?;
            let old = styles[key as usize];
            let style = table.border_styles[key as usize];
            let toggled = original.side(key) != Some(visible);
            if !toggled && old == style {
                continue;
            }
            let side = tree.child(group, WORD, name).ok_or_else(unsupported)?;
            let value = if visible { "single" } else { "nil" };
            let mut attrs = Vec::new();
            if toggled {
                attrs.push(("val", Some(value.to_owned())));
            }
            if style.color != old.color {
                attrs.push(("color", Some(color(style))));
            }
            if style.eighths != old.eighths {
                attrs.push(("sz", Some(style.eighths.to_string())));
            } else if toggled
                && visible
                && matches!(
                    tree.attribute_ns(side, WORD, "sz").as_deref(),
                    None | Some("0")
                )
            {
                attrs.push(("sz", Some("4".into())));
            }
            edits.replace(
                tree.span(side),
                update(tree, Some(side), tree.local_name(side), &attrs),
            );
        }
    } else {
        insert(tree, node, table, edits);
    }
    Ok(())
}

/// По схеме tblBorders стоит после tblInd и перед shd. Не пересобираем
/// весь tblPr: в нём могут быть расширения с собственными пространствами имён.
fn insert(tree: &XmlTree, node: NodeId, table: &Table, edits: &mut Edits) {
    let lines = lines("w:", table);
    let xml = format!("<w:tblBorders xmlns:w=\"{WORD}\">{lines}</w:tblBorders>");
    let Some(properties) = tree.child(node, WORD, "tblPr") else {
        let xml = format!("<w:tblPr xmlns:w=\"{WORD}\">{xml}</w:tblPr>");
        edits.insert(tree.open_tag(node).end, xml);
        return;
    };
    if let Some(inner) = tree.inner(properties) {
        let next = tree.elements(properties).find(|n| {
            tree.namespace(*n) == WORD
                && matches!(
                    tree.local_name(*n),
                    "shd"
                        | "tblLayout"
                        | "tblCellMar"
                        | "tblLook"
                        | "tblCaption"
                        | "tblDescription"
                        | "tblPrChange"
                )
        });
        edits.insert(next.map_or(inner.end, |n| tree.span(n).start), xml);
    } else {
        let name = tree.qualified_name(properties);
        let end = tree.span(properties).end;
        edits.replace(end - 2..end, format!(">{xml}</{name}>"));
    }
}
