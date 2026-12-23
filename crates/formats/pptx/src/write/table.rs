//! Таблица слайда.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_drawing::look::{color_xml, fill_xml, line_xml};
use ro_opc::ns;
use ro_slides::shapes::Line;
use ro_slides::{Anchor, CELL_INSETS, Cell, Table, TablePart, TableParts, TableStyle};

use super::slide::SlideWriter;
use super::text::{self, new_paragraphs};
use crate::PptxError;
use crate::read::tables::row_cells;
use ro_drawing::children::{CELL, Children, FILLS, TABLE};

const BORDERS: [&str; 4] = ["lnL", "lnT", "lnR", "lnB"];
const MARGINS: [&str; 4] = ["marL", "marT", "marR", "marB"];

pub(super) fn change(
    writer: &mut SlideWriter<'_, '_>,
    tree: &XmlTree,
    frame: NodeId,
    (old, new): (&Table, &Table),
    patch: &mut Patch,
) -> Result<(), PptxError> {
    let Some(node) = tree.descendants_named(frame, ns::DRAWING, "tbl").next() else {
        return Ok(());
    };
    let p = tree
        .prefix_for(node, ns::DRAWING)
        .unwrap_or_else(|| "a:".to_owned());
    if old.parts != new.parts || old.style != new.style {
        match tree.child(node, ns::DRAWING, "tblPr") {
            Some(known) => change_properties(tree, known, old, new, &p, patch),
            None => {
                if let Some(inner) = tree.inner(node) {
                    patch.insert(inner.start, properties_xml(new, &p));
                }
            }
        }
    }
    let rows: Vec<NodeId> = tree.children_named(node, ns::DRAWING, "tr").collect();
    let source = |at: usize| new.rows[at].source == Some(at as u32);
    let is_same = new.widths.len() == old.widths.len()
        && new.rows.len() == old.rows.len()
        && (0..new.rows.len()).all(source)
        && new.rows.iter().zip(&old.rows).all(|(new, old)| {
            let mut cells = new.cells.iter().zip(&old.cells);
            cells.all(|(new, old)| new.source.is_some() && new.source == old.source)
        });
    if let Some(grid) = tree.child(node, ns::DRAWING, "tblGrid")
        && new.widths != old.widths
    {
        match is_same {
            true => {
                let columns = tree.children_named(grid, ns::DRAWING, "gridCol");
                for (column, width) in columns.zip(&new.widths) {
                    patch.set_attribute(tree, column, "w", Some(&width.to_string()));
                }
            }
            false => patch.replace(tree.span(grid), grid_xml(new, &p)),
        }
    }
    if is_same {
        for ((node, old), new) in rows.iter().zip(&old.rows).zip(&new.rows) {
            if new.height != old.height {
                patch.set_attribute(tree, *node, "h", Some(&new.height.to_string()));
            }
            let cells = row_cells(tree, *node).into_iter();
            for ((node, old), new) in cells.zip(&old.cells).zip(&new.cells) {
                if new != old {
                    change_cell(writer, tree, node, (old, new), &p, patch)?;
                }
            }
        }
        return Ok(());
    }
    let known = |(row, column): (u32, u32)| {
        let node = *rows.get(row as usize)?;
        let node = *row_cells(tree, node).get(column as usize)?;
        Some((node, old.cell((row as usize, column as usize))?))
    };
    let mut content = String::new();
    for row in &new.rows {
        content.push_str(&format!("<{p}tr h=\"{}\">", row.height));
        for cell in &row.cells {
            match cell.source.and_then(known) {
                Some((node, old)) => {
                    let mut own = Patch::new();
                    // Ячейка переехала: за новым краем таблицы объединение
                    // из файла могло бы вырасти.
                    set_spans(tree, node, cell, &mut own);
                    let old = &Cell {
                        span: cell.span,
                        is_covered: cell.is_covered,
                        ..old.clone()
                    };
                    change_cell(writer, tree, node, (old, cell), &p, &mut own)?;
                    let xml = own.apply_within(tree.source(), tree.span(node));
                    content.push_str(&match xml {
                        Ok(xml) => xml,
                        Err(_) => cell_xml(writer, cell, &p)?,
                    });
                }
                None => content.push_str(&cell_xml(writer, cell, &p)?),
            }
        }
        content.push_str(&format!("</{p}tr>"));
    }
    match (rows.first(), rows.last()) {
        (Some(first), Some(last)) => {
            patch.replace(tree.span(*first).start..tree.span(*last).end, content);
        }
        _ => {
            if let Some(inner) = tree.inner(node) {
                patch.insert(inner.end, content);
            }
        }
    }
    Ok(())
}

/// Меняет стиль и выделенные части, не трогая остальное: направление письма,
/// собственную заливку и тень таблицы.
fn change_properties(
    tree: &XmlTree,
    node: NodeId,
    old: &Table,
    new: &Table,
    p: &str,
    patch: &mut Patch,
) {
    for ((name, was), (_, is)) in parts(&old.parts).into_iter().zip(parts(&new.parts)) {
        if was != is {
            patch.set_attribute(tree, node, name, is.then_some("1"));
        }
    }
    if old.style != new.style {
        let mut children = Children::new(tree, node, TABLE);
        children.set(&["tableStyle", "tableStyleId"], style_id(&new.style, p));
        children.write(patch);
    }
}

fn change_cell(
    writer: &mut SlideWriter<'_, '_>,
    tree: &XmlTree,
    node: NodeId,
    (old, new): (&Cell, &Cell),
    p: &str,
    patch: &mut Patch,
) -> Result<(), PptxError> {
    if (new.span, new.is_covered) != (old.span, old.is_covered) {
        set_spans(tree, node, new, patch);
    }
    if new.text != old.text
        && let Some(body) = tree.child(node, ns::DRAWING, "txBody")
    {
        let links = writer.links(&new.text, p)?;
        text::write(tree, body, &old.text, &new.text, &links, patch);
    }
    let is_plain = new.fill == old.fill
        && new.borders == old.borders
        && new.anchor == old.anchor
        && new.insets == old.insets;
    if is_plain {
        return Ok(());
    }
    let Some(known) = tree.child(node, ns::DRAWING, "tcPr") else {
        if let Some(inner) = tree.inner(node) {
            patch.insert(inner.end, cell_properties(writer, new, p)?);
        }
        return Ok(());
    };
    if new.anchor != old.anchor {
        patch.set_attribute(tree, known, "anchor", Some(anchor_name(new.anchor)));
    }
    for (at, name) in MARGINS.iter().enumerate() {
        if new.insets[at] != old.insets[at] {
            let value = new.insets[at].to_string();
            patch.set_attribute(tree, known, name, Some(&value));
        }
    }
    let mut children = Children::new(tree, known, CELL);
    for (at, name) in BORDERS.iter().enumerate() {
        if new.borders[at] != old.borders[at] {
            children.set(&[name], border_xml(new.borders[at].as_ref(), p, name));
        }
    }
    if new.fill != old.fill {
        children.set(FILLS, cell_fill(writer, new, p)?);
    }
    children.write(patch);
    Ok(())
}

fn cell_fill(writer: &mut SlideWriter<'_, '_>, cell: &Cell, p: &str) -> Result<String, PptxError> {
    let fill = cell.fill.as_ref();
    fill.map_or(Ok(String::new()), |fill| writer.fill(fill, p))
}

fn border_xml(line: Option<&Line>, p: &str, name: &str) -> String {
    line.map_or(String::new(), |line| line_xml(line, p, name))
}

fn set_spans(tree: &XmlTree, node: NodeId, cell: &Cell, patch: &mut Patch) {
    for (name, value) in spans(cell) {
        patch.set_attribute(tree, node, name, value.as_deref());
    }
}

fn spans(cell: &Cell) -> [(&'static str, Option<String>); 4] {
    let many = |count: u32| (count > 1).then(|| count.to_string());
    let none = |count: u32| (cell.is_covered && count == 0).then(|| "1".to_owned());
    [
        ("rowSpan", many(cell.span.1)),
        ("gridSpan", many(cell.span.0)),
        ("hMerge", none(cell.span.0)),
        ("vMerge", none(cell.span.1)),
    ]
}

fn anchor_name(anchor: Anchor) -> &'static str {
    match anchor {
        Anchor::Top => "t",
        Anchor::Middle => "ctr",
        Anchor::Bottom => "b",
    }
}

fn cell_properties(
    writer: &mut SlideWriter<'_, '_>,
    cell: &Cell,
    p: &str,
) -> Result<String, PptxError> {
    let mut attributes = String::new();
    for (at, name) in MARGINS.iter().enumerate() {
        if cell.insets[at] != CELL_INSETS[at] {
            attributes.push_str(&format!(" {name}=\"{}\"", cell.insets[at]));
        }
    }
    if cell.anchor != Anchor::Top {
        attributes.push_str(&format!(" anchor=\"{}\"", anchor_name(cell.anchor)));
    }
    // Порядок схемы: слева, справа, сверху, снизу.
    let borders: String = [0, 2, 1, 3]
        .into_iter()
        .map(|at| border_xml(cell.borders[at].as_ref(), p, BORDERS[at]))
        .collect();
    let fill = cell_fill(writer, cell, p)?;
    Ok(match borders.is_empty() && fill.is_empty() {
        true => format!("<{p}tcPr{attributes}/>"),
        false => format!("<{p}tcPr{attributes}>{borders}{fill}</{p}tcPr>"),
    })
}

fn cell_xml(writer: &mut SlideWriter<'_, '_>, cell: &Cell, p: &str) -> Result<String, PptxError> {
    let spans: String = spans(cell)
        .into_iter()
        .filter_map(|(name, value)| Some(format!(" {name}=\"{}\"", value?)))
        .collect();
    let links = writer.links(&cell.text, p)?;
    Ok(format!(
        "<{p}tc{spans}><{p}txBody><{p}bodyPr/><{p}lstStyle/>{}</{p}txBody>{}</{p}tc>",
        new_paragraphs(p, &cell.text, &links),
        cell_properties(writer, cell, p)?
    ))
}

fn grid_xml(table: &Table, p: &str) -> String {
    let columns: String = table
        .widths
        .iter()
        .map(|width| format!("<{p}gridCol w=\"{width}\"/>"))
        .collect();
    format!("<{p}tblGrid>{columns}</{p}tblGrid>")
}

/// Выделенные части таблицы под именами атрибутов.
fn parts(own: &TableParts) -> [(&'static str, bool); 6] {
    [
        ("firstRow", own.first_row),
        ("firstCol", own.first_column),
        ("lastRow", own.last_row),
        ("lastCol", own.last_column),
        ("bandRow", own.banded_rows),
        ("bandCol", own.banded_columns),
    ]
}

fn style_id(style: &str, p: &str) -> String {
    match style {
        "" => String::new(),
        style => format!("<{p}tableStyleId>{}</{p}tableStyleId>", escape_text(style)),
    }
}

fn properties_xml(table: &Table, p: &str) -> String {
    let parts = parts(&table.parts).into_iter().filter(|(_, on)| *on);
    let parts: String = parts.map(|(name, _)| format!(" {name}=\"1\"")).collect();
    match style_id(&table.style, p) {
        style if style.is_empty() => format!("<{p}tblPr{parts}/>"),
        style => format!("<{p}tblPr{parts}>{style}</{p}tblPr>"),
    }
}

/// Таблица целиком.
pub(super) fn new(writer: &mut SlideWriter<'_, '_>, table: &Table) -> Result<String, PptxError> {
    let p = "a:";
    let mut rows = String::new();
    for row in &table.rows {
        rows.push_str(&format!("<{p}tr h=\"{}\">", row.height));
        for cell in &row.cells {
            rows.push_str(&cell_xml(writer, cell, p)?);
        }
        rows.push_str(&format!("</{p}tr>"));
    }
    Ok(format!(
        "<{p}tbl>{}{}{rows}</{p}tbl>",
        properties_xml(table, p),
        grid_xml(table, p)
    ))
}

/// Описание стиля таблицы для `tableStyles.xml`.
pub(super) fn style_xml(style: &TableStyle, p: &str) -> String {
    let part = |name: &str, part: &TablePart| {
        if *part == TablePart::default() {
            return String::new();
        }
        let switch = |name: &str, on: Option<bool>| {
            on.map_or(String::new(), |on| {
                format!(" {name}=\"{}\"", if on { "on" } else { "off" })
            })
        };
        let text = match (part.bold, part.italic, &part.color) {
            (None, None, None) => String::new(),
            (bold, italic, color) => {
                let color = color.as_ref().map_or(String::new(), |color| {
                    format!(
                        "<{p}fontRef idx=\"minor\"><{p}prstClr val=\"black\"/></{p}fontRef>{}",
                        color_xml(color, p)
                    )
                });
                format!(
                    "<{p}tcTxStyle{}{}>{color}</{p}tcTxStyle>",
                    switch("b", bold),
                    switch("i", italic)
                )
            }
        };
        let names = ["left", "top", "right", "bottom", "insideH", "insideV"];
        // Порядок схемы: слева, справа, сверху, снизу.
        let borders: String = [0, 2, 1, 3, 4, 5]
            .into_iter()
            .filter_map(|at| {
                let line = line_xml(part.borders[at].as_ref()?, p, "ln");
                let name = names[at];
                Some(format!("<{p}{name}>{line}</{p}{name}>"))
            })
            .collect();
        let fill = part.fill.as_ref().map_or(String::new(), |fill| {
            format!("<{p}fill>{}</{p}fill>", fill_xml(fill, p, &mut |_| None))
        });
        format!(
            "<{p}{name}>{text}<{p}tcStyle><{p}tcBdr>{borders}</{p}tcBdr>{fill}</{p}tcStyle></{p}{name}>"
        )
    };
    format!(
        "<{p}tblStyle styleId=\"{}\" styleName=\"{}\">{}{}{}{}{}{}{}{}{}</{p}tblStyle>",
        style.id,
        ro_codecs::xml::escape_attribute(&style.name),
        part("wholeTbl", &style.whole),
        part("band1H", &style.rows[0]),
        part("band2H", &style.rows[1]),
        part("band1V", &style.columns[0]),
        part("band2V", &style.columns[1]),
        part("lastCol", &style.last_column),
        part("firstCol", &style.first_column),
        part("lastRow", &style.last_row),
        part("firstRow", &style.first_row),
    )
}
