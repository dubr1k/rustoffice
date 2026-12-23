//! Таблицы слайдов и их стили.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Styles;
use ro_drawing::look::Context;
use ro_opc::{Package, ns};
use ro_slides::shapes::Line;
use ro_slides::{Borders, CELL_INSETS, Cell, Row, Table, TablePart, TableParts, TableStyle};

use super::links::Links;
use super::text::{anchor, paragraphs};
use super::{flag, number, related};
use crate::PptxError;

/// Сколько пропущенных ячеек допустимо сверх записанных.
const SPARE: usize = 100;

/// Таблица слайда. `None` — запись повреждена так, что показать её нельзя.
pub(super) fn table(context: &Context<'_>, node: NodeId, links: Links<'_>) -> Option<Table> {
    let tree = context.tree;
    let grid = tree.child(node, ns::DRAWING, "tblGrid");
    let columns = grid
        .into_iter()
        .flat_map(|grid| tree.children_named(grid, ns::DRAWING, "gridCol"));
    let widths: Vec<i64> = columns.map(|column| length(tree, column, "w")).collect();
    let nodes: Vec<NodeId> = tree.children_named(node, ns::DRAWING, "tr").collect();
    let counts = nodes.iter().map(|row| row_cells(tree, *row).len());
    let (known, missing) = counts.fold((0, 0), |(known, missing), count| {
        (known + count, missing + widths.len().saturating_sub(count))
    });
    if missing > known + SPARE || widths.is_empty() {
        return None;
    }
    let properties = tree.child(node, ns::DRAWING, "tblPr");
    let part = |name| properties.is_some_and(|node| flag(tree, node, name) == Some(true));
    let style = properties.and_then(|node| tree.child(node, ns::DRAWING, "tableStyleId"));
    let size = (nodes.len(), widths.len());
    let rows = nodes.into_iter().enumerate().map(|(at, row)| {
        let cells = row_cells(tree, row).into_iter().enumerate();
        let mut cells: Vec<Cell> = cells
            .map(|(column, node)| cell(context, node, (at, column), size, links))
            .collect();
        // Строка короче сетки встречается в повреждённых файлах.
        while cells.len() < widths.len() {
            cells.push(Cell::new(""));
        }
        Row {
            source: Some(at as u32),
            height: length(tree, row, "h"),
            cells,
        }
    });
    Some(Table {
        rows: rows.collect(),
        style: style.map(|node| tree.text(node)).unwrap_or_default(),
        parts: TableParts {
            first_row: part("firstRow"),
            last_row: part("lastRow"),
            first_column: part("firstCol"),
            last_column: part("lastCol"),
            banded_rows: part("bandRow"),
            banded_columns: part("bandCol"),
        },
        widths,
    })
}

/// Ширина или высота в пределах слайда наибольшего размера.
fn length(tree: &XmlTree, node: NodeId, name: &str) -> i64 {
    number(tree, node, name).unwrap_or(0).clamp(0, 51_206_400)
}

pub(crate) fn row_cells(tree: &XmlTree, row: NodeId) -> Vec<NodeId> {
    tree.children_named(row, ns::DRAWING, "tc").collect()
}

fn cell(
    context: &Context<'_>,
    node: NodeId,
    (row, column): (usize, usize),
    (rows, columns): (usize, usize),
    links: Links<'_>,
) -> Cell {
    let tree = context.tree;
    let properties = tree.child(node, ns::DRAWING, "tcPr");
    let border = |name: &str| {
        let line = tree.child(properties?, ns::DRAWING, name)?;
        Some(context.line(line, &Line::default()))
    };
    let inset = |name: &str| number(tree, properties?, name);
    let side = |at: usize, name: &str| inset(name).unwrap_or(CELL_INSETS[at]);
    let across = flag(tree, node, "hMerge") == Some(true);
    let down = flag(tree, node, "vMerge") == Some(true);
    // Объединение не выходит за край таблицы.
    let span = |is_covered: bool, name: &str, room: usize| match is_covered {
        true => 0,
        false => number(tree, node, name)
            .unwrap_or(1)
            .clamp(1, room.max(1) as u32),
    };
    let body = tree.child(node, ns::DRAWING, "txBody");
    let mut text = body
        .map(|body| paragraphs(context, body, links))
        .unwrap_or_default();
    if text.is_empty() {
        text = Cell::new("").text;
    }
    Cell {
        source: Some((row as u32, column as u32)),
        text,
        span: (
            span(across, "gridSpan", columns.saturating_sub(column)),
            span(down, "rowSpan", rows - row),
        ),
        is_covered: across || down,
        fill: properties.and_then(|node| {
            // Линии границ — тоже заливки, но лежат глубже.
            context.fill(node)
        }),
        borders: [border("lnL"), border("lnT"), border("lnR"), border("lnB")],
        anchor: properties
            .and_then(|node| anchor(tree, node))
            .unwrap_or_default(),
        insets: [
            side(0, "marL"),
            side(1, "marT"),
            side(2, "marR"),
            side(3, "marB"),
        ],
    }
}

/// Стили из `tableStyles.xml` и стиль новой таблицы. Недостающие стандартные
/// стили добавляются: PowerPoint обходится без их описания.
pub(super) fn styles(
    package: &Package,
    main: &str,
    theme: &Styles,
) -> Result<(Vec<TableStyle>, String), PptxError> {
    let mut output = Vec::new();
    let mut standard = TableStyle::STANDARD.to_owned();
    if let Some(part) = related(package, main, "tableStyles")? {
        let tree = package.xml(&part)?;
        let context = Context::new(&tree, &|_| None);
        if let Some(id) = tree.attribute(tree.root(), "def") {
            standard = id.into_owned();
        }
        let nodes = tree.children_named(tree.root(), ns::DRAWING, "tblStyle");
        output.extend(nodes.map(|node| style(&context, theme, node)));
    }
    for known in TableStyle::built_in() {
        if !output.iter().any(|own: &TableStyle| own.id == known.id) {
            output.push(known);
        }
    }
    Ok((output, standard))
}

fn style(context: &Context<'_>, theme: &Styles, node: NodeId) -> TableStyle {
    let tree = context.tree;
    let text = |name| {
        let value = tree.attribute(node, name);
        value.map(|value| value.into_owned()).unwrap_or_default()
    };
    let get = |name: &str| {
        let part = tree.child(node, ns::DRAWING, name);
        part.map(|part| table_part(context, theme, part))
            .unwrap_or_default()
    };
    TableStyle {
        id: text("styleId"),
        name: text("styleName"),
        whole: get("wholeTbl"),
        rows: [get("band1H"), get("band2H")],
        columns: [get("band1V"), get("band2V")],
        first_row: get("firstRow"),
        last_row: get("lastRow"),
        first_column: get("firstCol"),
        last_column: get("lastCol"),
    }
}

fn table_part(context: &Context<'_>, theme: &Styles, node: NodeId) -> TablePart {
    let tree = context.tree;
    let text = tree.child(node, ns::DRAWING, "tcTxStyle");
    let look = tree.child(node, ns::DRAWING, "tcStyle");
    let switch = |name: &str| match tree.attribute(text?, name)?.as_ref() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    let edges = look.and_then(|node| tree.child(node, ns::DRAWING, "tcBdr"));
    let edge = |name: &str| {
        let holder = tree.child(edges?, ns::DRAWING, name)?;
        if let Some(line) = tree.child(holder, ns::DRAWING, "ln") {
            return Some(context.line(line, &Line::default()));
        }
        let reference = tree.child(holder, ns::DRAWING, "lnRef")?;
        let color = context.color_in(reference);
        theme.line(number(tree, reference, "idx")?, color.as_ref())
    };
    let borders: Borders = [
        edge("left"),
        edge("top"),
        edge("right"),
        edge("bottom"),
        edge("insideH"),
        edge("insideV"),
    ];
    let fill = look.and_then(|node| tree.child(node, ns::DRAWING, "fill"));
    let reference = look.and_then(|node| tree.child(node, ns::DRAWING, "fillRef"));
    TablePart {
        bold: switch("b"),
        italic: switch("i"),
        // Цвет стоит рядом со ссылкой на шрифт, а не внутри неё.
        color: text.and_then(|node| context.color_in(node)),
        fill: fill.and_then(|node| context.fill(node)).or_else(|| {
            let reference = reference?;
            let color = context.color_in(reference);
            theme.fill(number(tree, reference, "idx")?, color.as_ref())
        }),
        borders,
    }
}
