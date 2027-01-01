//! Таблицы и их стили.

use ro_codecs::xml::NodeId;
use ro_manuscript::{Cell, Edge, Merge, ParagraphLook, Row, Table, TextLook, VerticalAlign};
use ro_opc::{OpcError, ns};

use super::{Part, Reader};

/// Линии таблицы: сверху, справа, снизу, слева, между строками и столбцами.
type Edges = [Option<Edge>; 6];

/// Части таблицы со своим видом, следующая важнее предыдущей.
const PARTS: [&str; 8] = [
    "band1Vert",
    "band2Vert",
    "band1Horz",
    "band2Horz",
    "firstRow",
    "lastRow",
    "firstCol",
    "lastCol",
];

/// Вид всей таблицы или одной её части.
#[derive(Debug, Clone, Default)]
struct Area {
    edges: Edges,
    margins: [Option<i32>; 4],
    fill: Option<[u8; 3]>,
    text: TextLook,
    paragraph: ParagraphLook,
}

impl Area {
    fn over(&self, base: &Self) -> Self {
        Self {
            edges: std::array::from_fn(|side| self.edges[side].or(base.edges[side])),
            margins: std::array::from_fn(|side| self.margins[side].or(base.margins[side])),
            fill: self.fill.or(base.fill),
            text: self.text.over(&base.text),
            paragraph: self.paragraph.over(&base.paragraph),
        }
    }

    /// Линии ячейки. `ends` — какие её стороны лежат на краю части: сверху,
    /// справа, снизу, слева.
    fn sides(&self, ends: [bool; 4]) -> [Option<Edge>; 4] {
        std::array::from_fn(|side| match ends[side] {
            true => self.edges[side],
            false => self.edges[4 + side % 2],
        })
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct TableStyle {
    whole: Area,
    margins: [Option<i32>; 4],
    /// Сколько строк и столбцов в полосе.
    bands: [Option<usize>; 2],
    parts: [Option<Area>; PARTS.len()],
}

impl TableStyle {
    pub fn over(&self, base: &Self) -> Self {
        Self {
            whole: self.whole.over(&base.whole),
            margins: std::array::from_fn(|side| self.margins[side].or(base.margins[side])),
            bands: std::array::from_fn(|side| self.bands[side].or(base.bands[side])),
            parts: std::array::from_fn(|at| match (&self.parts[at], &base.parts[at]) {
                (Some(own), Some(base)) => Some(own.over(base)),
                (own, base) => own.clone().or_else(|| base.clone()),
            }),
        }
    }

    /// Вид ячейки: части накладываются друг на друга. Линии здесь — её
    /// стороны, внутренних уже нет.
    fn cell(&self, place: &Place) -> Area {
        let Place { row, column, .. } = *place;
        let last = [place.rows - 1, place.columns - 1];
        let mut output = Area {
            edges: [None; 6],
            ..self.whole.clone()
        };
        let whole = [row == 0, column == last[1], row == last[0], column == 0];
        let mut edges = self.whole.sides(whole);
        for (at, part) in self.parts.iter().enumerate() {
            let Some(part) = part else { continue };
            let band = |axis: usize, place: usize, skip: bool, is_odd: bool| {
                let size = self.bands[axis].unwrap_or(1).max(1);
                let place = place.checked_sub(usize::from(skip))?;
                let is_own = (place / size).is_multiple_of(2) == is_odd;
                is_own.then_some([place % size == 0, place % size == size - 1])
            };
            let shown = &place.shown;
            // Начало и конец части по строкам и по столбцам.
            let ends = match PARTS[at] {
                "band1Vert" | "band2Vert" if shown.columns => {
                    band(1, column, shown.first_column, at == 0)
                        .map(|own| ([whole[0], whole[2]], own))
                }
                "band1Horz" | "band2Horz" if shown.rows => {
                    band(0, row, shown.first_row, at == 2).map(|own| (own, [whole[3], whole[1]]))
                }
                "firstRow" if shown.first_row && row == 0 => {
                    Some(([true; 2], [whole[3], whole[1]]))
                }
                "lastRow" if shown.last_row && row == last[0] => {
                    Some(([true; 2], [whole[3], whole[1]]))
                }
                "firstCol" if shown.first_column && column == 0 => {
                    Some(([whole[0], whole[2]], [true; 2]))
                }
                "lastCol" if shown.last_column && column == last[1] => {
                    Some(([whole[0], whole[2]], [true; 2]))
                }
                _ => None,
            };
            if let Some(([top, bottom], [left, right])) = ends {
                let own = part.sides([top, right, bottom, left]);
                edges = std::array::from_fn(|side| own[side].or(edges[side]));
                output = part.over(&output);
            }
        }
        output.edges = [None; 6];
        output.edges[..4].copy_from_slice(&edges);
        output
    }
}

/// Какие части стиля таблица просит показать.
#[derive(Debug, Clone, Copy)]
struct Shown {
    first_row: bool,
    last_row: bool,
    first_column: bool,
    last_column: bool,
    rows: bool,
    columns: bool,
}

impl Shown {
    fn read(part: &Part, node: Option<NodeId>) -> Self {
        let whole = node.and_then(|node| part.attribute(node, "val"));
        let whole = whole.and_then(|text| u16::from_str_radix(&text, 16).ok());
        // Без указаний Word показывает шапку, первый столбец и полосы строк.
        let whole = whole.unwrap_or(0x04A0);
        let is_on = |name: &str, bit: u16| {
            let own = node.and_then(|node| part.attribute(node, name));
            own.map_or(whole & bit != 0, |own| matches!(&*own, "1" | "true" | "on"))
        };
        Self {
            first_row: is_on("firstRow", 0x20),
            last_row: is_on("lastRow", 0x40),
            first_column: is_on("firstColumn", 0x80),
            last_column: is_on("lastColumn", 0x100),
            rows: !is_on("noHBand", 0x200),
            columns: !is_on("noVBand", 0x400),
        }
    }
}

/// Место ячейки в таблице.
struct Place {
    row: usize,
    rows: usize,
    column: usize,
    columns: usize,
    shown: Shown,
}

fn edges(part: &Part, node: Option<NodeId>) -> Edges {
    let edge = |names: &[&str]| part.edge(node?, names);
    [
        edge(&["top"]),
        edge(&["right", "end"]),
        edge(&["bottom"]),
        edge(&["left", "start"]),
        edge(&["insideH"]),
        edge(&["insideV"]),
    ]
}

fn margins(part: &Part, node: Option<NodeId>) -> [Option<i32>; 4] {
    [
        ["top", "top"],
        ["end", "right"],
        ["bottom", "bottom"],
        ["start", "left"],
    ]
    .map(|names| {
        let side = names.iter().find_map(|name| part.child(node?, name))?;
        match part.attribute(side, "type").as_deref() {
            Some("nil") => Some(0),
            Some("dxa") | None => part.length(side, "w").map(|width| width.max(0)),
            _ => None,
        }
    })
}

impl Reader<'_> {
    pub(super) fn table_style(&self, part: &Part, node: NodeId) -> TableStyle {
        let own = part.child(node, "tblPr");
        let area = |node: NodeId| {
            let cell = part.child(node, "tcPr");
            let table = part.child(node, "tblPr");
            let borders = |node: Option<NodeId>, name: &str| {
                edges(part, node.and_then(|node| part.child(node, name)))
            };
            let (cells, table) = (borders(cell, "tcBorders"), borders(table, "tblBorders"));
            Area {
                edges: std::array::from_fn(|side| cells[side].or(table[side])),
                margins: margins(part, cell.and_then(|node| part.child(node, "tcMar"))),
                fill: cell.and_then(|node| part.fill(node)),
                text: part
                    .child(node, "rPr")
                    .map(|node| self.text_look(part, node))
                    .unwrap_or_default(),
                paragraph: part
                    .child(node, "pPr")
                    .map(|node| self.paragraph_look(part, node))
                    .unwrap_or_default(),
            }
        };
        let mut parts: [Option<Area>; PARTS.len()] = Default::default();
        for node in part.tree.children_named(node, ns::WORD, "tblStylePr") {
            let kind = part.attribute(node, "type");
            let at = PARTS.iter().position(|own| kind.as_deref() == Some(own));
            if let Some(at) = at {
                parts[at] = Some(area(node));
            }
        }
        let band = |name: &str| part.value(own?, name)?.parse().ok();
        TableStyle {
            whole: area(node),
            margins: margins(part, own.and_then(|node| part.child(node, "tblCellMar"))),
            bands: [band("tblStyleRowBandSize"), band("tblStyleColBandSize")],
            parts,
        }
    }

    pub(super) fn table(&mut self, part: &Part, node: NodeId) -> Result<Table, OpcError> {
        let tree = &part.tree;
        let own = part.child(node, "tblPr");
        let name = own.and_then(|node| part.value(node, "tblStyle"));
        let base = name.and_then(|name| self.tables.get(&name)).cloned();
        let direct = TableStyle {
            whole: Area {
                edges: edges(part, own.and_then(|node| part.child(node, "tblBorders"))),
                ..Area::default()
            },
            margins: margins(part, own.and_then(|node| part.child(node, "tblCellMar"))),
            ..TableStyle::default()
        };
        let style = direct.over(&base.unwrap_or_default());
        let shown = Shown::read(part, own.and_then(|node| part.child(node, "tblLook")));
        let grid = part.child(node, "tblGrid");
        let grid = grid
            .into_iter()
            .flat_map(|grid| tree.children_named(grid, ns::WORD, "gridCol"));
        let widths = grid
            .map(|column| part.length(column, "w").unwrap_or(1440))
            .collect();
        let indent = own.and_then(|node| part.child(node, "tblInd"));
        let mut table = Table {
            widths,
            rows: Vec::new(),
            align: own.and_then(|node| part.align(node)),
            indent: indent
                .and_then(|node| part.length(node, "w"))
                .unwrap_or_default(),
            margins: style.margins.iter().any(Option::is_some).then(|| {
                let [top, right, bottom, left] = style.margins;
                [
                    top.unwrap_or(0),
                    right.unwrap_or(108),
                    bottom.unwrap_or(0),
                    left.unwrap_or(108),
                ]
            }),
        };
        let mut rows = Vec::new();
        collect(part, node, "tr", &mut rows);
        for (index, row) in rows.iter().enumerate() {
            let place = Place {
                row: index,
                rows: rows.len(),
                column: 0,
                columns: 1,
                shown,
            };
            let row = self.row(part, *row, &style, place)?;
            table.rows.push(row);
        }
        Ok(table)
    }

    fn row(
        &mut self,
        part: &Part,
        node: NodeId,
        style: &TableStyle,
        mut place: Place,
    ) -> Result<Row, OpcError> {
        let mut row = Row::default();
        let exceptions = part.child(node, "tblPrEx");
        let row_margins = margins(
            part,
            exceptions.and_then(|node| part.child(node, "tblCellMar")),
        );
        let own = part.child(node, "trPr");
        if let Some(own) = own {
            row.is_heading = part.flag(own, "tblHeader").unwrap_or_default();
            if let Some(height) = part.child(own, "trHeight") {
                let is_exact = part.attribute(height, "hRule").as_deref() == Some("exact");
                row.height = part.length(height, "val").map(|value| (value, is_exact));
            }
            let before = part
                .value(own, "gridBefore")
                .and_then(|value| value.parse().ok());
            if let Some(columns) = before.filter(|columns| (1..=63).contains(columns)) {
                row.cells.push(Cell {
                    columns,
                    ..Cell::default()
                });
            }
        }
        let mut cells = Vec::new();
        collect(part, node, "tc", &mut cells);
        place.columns = cells.len();
        for (index, node) in cells.iter().enumerate() {
            place.column = index;
            let own = part.child(*node, "tcPr");
            let value = |name: &str| part.value(own?, name);
            let direct = edges(part, own.and_then(|node| part.child(node, "tcBorders")));
            let cell_margins = margins(part, own.and_then(|node| part.child(node, "tcMar")));
            let base = style.cell(&place);
            let mut cell = Cell {
                columns: value("gridSpan")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1)
                    .clamp(1, 16_384),
                merge: match own.and_then(|own| part.child(own, "vMerge")) {
                    None => Merge::None,
                    Some(node) => match part.attribute(node, "val").as_deref() {
                        Some("restart") => Merge::Start,
                        _ => Merge::Below,
                    },
                },
                edges: std::array::from_fn(|side| direct[side].or(base.edges[side])),
                margins: std::array::from_fn(|side| {
                    cell_margins[side]
                        .or(row_margins[side])
                        .or(base.margins[side])
                }),
                fill: own.and_then(|own| part.fill(own)).or(base.fill),
                align: match value("vAlign").as_deref() {
                    Some("center") => VerticalAlign::Center,
                    Some("bottom") => VerticalAlign::Bottom,
                    _ => VerticalAlign::Top,
                },
                blocks: self.blocks(part, *node)?,
            };
            self.underlay(&mut cell.blocks, &base.text, &base.paragraph);
            row.cells.push(cell);
        }
        Ok(row)
    }
}

/// Строки или ячейки, в том числе внутри элементов управления.
fn collect(part: &Part, node: NodeId, name: &str, output: &mut Vec<NodeId>) {
    for child in part.tree.elements(node) {
        match part.tree.local_name(child) {
            local if local == name => output.push(child),
            "sdt" | "sdtContent" | "customXml" | "ins" => collect(part, child, name, output),
            _ => {}
        }
    }
}
