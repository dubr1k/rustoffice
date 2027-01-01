//! Границы, заливка, жирность и цвет букв таблиц из стилей, строк и ячеек.
//! Остальное оформление таблиц из стиля окно пока не показывает, в файле оно
//! сохраняется.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{
    CellAlign, CellLook, CellMargins, Edge, Edges, Fill, StyleParts, TableEdges, TablePart,
    TableStyle,
};

use super::borders::{self, SIDES};
use super::{attribute, child_value, is_on, properties, toggle};

/// Стили таблиц по идентификатору вместе с унаследованным.
#[derive(Default)]
pub(crate) struct TableStyles {
    known: HashMap<String, Arc<TableStyle>>,
    /// Стиль таблиц, у которых он не указан.
    default: Option<String>,
}

const PARTS: [(&str, TablePart); 12] = [
    ("band1Vert", TablePart::OddColumns),
    ("band2Vert", TablePart::EvenColumns),
    ("band1Horz", TablePart::OddRows),
    ("band2Horz", TablePart::EvenRows),
    ("firstRow", TablePart::FirstRow),
    ("lastRow", TablePart::LastRow),
    ("firstCol", TablePart::FirstColumn),
    ("lastCol", TablePart::LastColumn),
    ("nwCell", TablePart::TopLeft),
    ("neCell", TablePart::TopRight),
    ("swCell", TablePart::BottomLeft),
    ("seCell", TablePart::BottomRight),
];

impl TableStyles {
    pub fn read(tree: &XmlTree) -> Self {
        let styles = tree.children_named(tree.root(), ns::WORD, "style");
        let mut nodes = HashMap::new();
        let mut default = None;
        for node in styles {
            if attribute(tree, node, "type").as_deref() != Some("table") {
                continue;
            }
            let Some(id) = attribute(tree, node, "styleId") else {
                continue;
            };
            let is_default = attribute(tree, node, "default");
            if is_on(Some(is_default.as_deref().unwrap_or("0"))) {
                default = Some(id.clone());
            }
            nodes.insert(id, node);
        }
        let known = nodes.keys().map(|id| {
            let style = resolve(tree, &nodes, id);
            (id.clone(), Arc::new(style))
        });
        Self {
            known: known.collect(),
            default,
        }
    }

    fn find(&self, id: Option<&str>) -> Option<Arc<TableStyle>> {
        let known = id.and_then(|id| self.known.get(id));
        let known = known.or_else(|| self.known.get(self.default.as_ref()?));
        known.map(Arc::clone)
    }
}

/// Стиль поверх своих предков. Замкнутая цепочка обрывается.
fn resolve(tree: &XmlTree, nodes: &HashMap<String, NodeId>, id: &str) -> TableStyle {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut next = Some(id.to_owned());
    while let Some(id) = next.take() {
        let Some(node) = nodes.get(&id) else { break };
        next = child_value(tree, *node, "basedOn");
        if !seen.insert(id) {
            break;
        }
        chain.push(*node);
    }
    let mut style = TableStyle::default();
    for node in chain.into_iter().rev() {
        cover(&mut style.edges, look(tree, node));
        style.look = letters(tree, node).over(style.look);
        let properties = tree.child(node, ns::WORD, "tblPr");
        if let Some(node) = properties.and_then(|node| tree.child(node, ns::WORD, "tblCellMar")) {
            style.margins = margins(tree, node, style.margins);
        }
        let names = ["tblStyleRowBandSize", "tblStyleColBandSize"];
        for (size, name) in style.bands.iter_mut().zip(names) {
            let value = properties.and_then(|node| child_value(tree, node, name));
            if let Some(value) = value.and_then(|value| value.parse::<u32>().ok()) {
                *size = value.min(1000);
            }
        }
        for part in tree.children_named(node, ns::WORD, "tblStylePr") {
            let kind = attribute(tree, part, "type");
            let kind = PARTS
                .into_iter()
                .find(|(name, _)| kind.as_deref() == Some(name));
            if let Some((_, kind)) = kind {
                cover(style.parts.entry(kind).or_default(), look(tree, part));
                let known = style.looks.entry(kind).or_default();
                *known = letters(tree, part).over(*known);
            }
        }
    }
    style
}

/// Границы, которые стиль или его часть задаёт таблице и ячейкам.
fn look(tree: &XmlTree, node: NodeId) -> Edges {
    let mut edges = group(tree, tree.path(node, ns::WORD, &["tblPr", "tblBorders"]));
    let cells = tree.path(node, ns::WORD, &["tcPr", "tcBorders"]);
    cover(&mut edges, group(tree, cells));
    edges
}

/// Заливка и буквы стиля или его части.
fn letters(tree: &XmlTree, node: NodeId) -> CellLook {
    let fill = |name| {
        let owner = tree.child(node, ns::WORD, name)?;
        properties::shading(tree, owner)
    };
    let text = tree.child(node, ns::WORD, "rPr");
    let on = |name| toggle(tree, text?, name);
    let paragraph = tree.child(node, ns::WORD, "pPr");
    let paragraph = properties::paragraph_format(tree, paragraph);
    CellLook {
        fill: fill("tcPr").or_else(|| fill("tblPr")),
        bold: on("b"),
        italic: on("i"),
        color: text
            .and_then(|text| child_value(tree, text, "color"))
            .and_then(|value| properties::color(&value)),
        alignment: paragraph.alignment,
        space_before: paragraph.space_before,
        space_after: paragraph.space_after,
        auto_before: paragraph.auto_before,
        auto_after: paragraph.auto_after,
        line: paragraph.line,
        contextual: paragraph.contextual,
    }
}

/// Незаданные стороны наследуются отдельно. Явный ноль отменяет поле.
pub(super) fn margins(tree: &XmlTree, node: NodeId, mut base: CellMargins) -> CellMargins {
    let sides = [
        ["start", "left"],
        ["top", "top"],
        ["end", "right"],
        ["bottom", "bottom"],
    ];
    for (margin, names) in base.0.iter_mut().zip(sides) {
        let side = names
            .iter()
            .find_map(|name| tree.child(node, ns::WORD, name));
        if let Some(side) = side {
            let value = match attribute(tree, side, "type").as_deref() {
                Some("nil") => Some(0),
                Some("dxa") | None => properties::length(tree, side, "w"),
                _ => None,
            };
            if let Some(value) = value {
                *margin = value.clamp(0, 1440);
            }
        }
    }
    base
}

/// Собственные заливка и место текста ячейки.
pub(super) fn cell_look(tree: &XmlTree, node: NodeId) -> Option<(Option<Fill>, CellAlign)> {
    let own = tree.child(node, ns::WORD, "tcPr")?;
    let fill = properties::shading(tree, own);
    let align = match child_value(tree, own, "vAlign").as_deref() {
        Some("center" | "both") => CellAlign::Center,
        Some("bottom") => CellAlign::Bottom,
        _ => CellAlign::Top,
    };
    (fill.is_some() || align != CellAlign::Top).then_some((fill, align))
}

/// Высота строки. Точная высота действует как наименьшая: текст не обрезается.
pub(super) fn height(tree: &XmlTree, node: NodeId) -> Option<u32> {
    let own = tree.path(node, ns::WORD, &["trPr", "trHeight"])?;
    let value = properties::length(tree, own, "val")?;
    u32::try_from(value)
        .ok()
        .filter(|value| (1..=31_680).contains(value))
}

fn cover(edges: &mut Edges, with: Edges) {
    for (edge, new) in edges.iter_mut().zip(with) {
        if new != Edge::Unset {
            *edge = new;
        }
    }
}

/// Стороны из `w:tblBorders` или `w:tcBorders`.
fn group(tree: &XmlTree, node: Option<NodeId>) -> Edges {
    let Some(group) = node else {
        return Edges::default();
    };
    SIDES.map(|name| {
        // В новых документах боковые стороны названы по направлению письма.
        let other = match name {
            "left" => "start",
            "right" => "end",
            name => name,
        };
        let side = tree
            .child(group, ns::WORD, name)
            .or_else(|| tree.child(group, ns::WORD, other));
        let Some(side) = side else { return Edge::Unset };
        match attribute(tree, side, "val").as_deref() {
            Some("nil" | "none") => Edge::Hidden,
            _ => Edge::Line(borders::style(tree, side)),
        }
    })
}

/// Включённые части стиля из `w:tblLook`.
fn parts(tree: &XmlTree, look: Option<NodeId>) -> StyleParts {
    let Some(look) = look else {
        return StyleParts::default();
    };
    let mask = attribute(tree, look, "val");
    let mask = mask.and_then(|mask| u32::from_str_radix(&mask, 16).ok());
    // Именованные признаки появились позже маски и важнее её.
    let flag = |name: &str, bit: u32| match attribute(tree, look, name) {
        Some(value) => is_on(Some(&value)),
        None => mask.unwrap_or(0) & bit != 0,
    };
    StyleParts {
        first_row: flag("firstRow", 0x0020),
        last_row: flag("lastRow", 0x0040),
        first_column: flag("firstColumn", 0x0080),
        last_column: flag("lastColumn", 0x0100),
        row_bands: !flag("noHBand", 0x0200),
        column_bands: !flag("noVBand", 0x0400),
    }
}

/// Линии таблицы без строк и ячеек.
pub(super) fn table(tree: &XmlTree, node: NodeId, styles: &TableStyles) -> TableEdges {
    let properties = tree.child(node, ns::WORD, "tblPr");
    let style = properties.and_then(|node| child_value(tree, node, "tblStyle"));
    let look = properties.and_then(|node| tree.child(node, ns::WORD, "tblLook"));
    TableEdges {
        own: group(tree, tree.path(node, ns::WORD, &["tblPr", "tblBorders"])),
        style: styles.find(style.as_deref()),
        parts: parts(tree, look),
        ..TableEdges::default()
    }
}

/// Границы строки-исключения. `None` — своих нет.
pub(super) fn row(tree: &XmlTree, node: NodeId) -> Option<Edges> {
    let own = tree.path(node, ns::WORD, &["tblPrEx", "tblBorders"])?;
    Some(group(tree, Some(own)))
}

/// Собственные границы ячейки.
pub(super) fn cell(tree: &XmlTree, node: NodeId) -> Option<Edges> {
    let own = tree.path(node, ns::WORD, &["tcPr", "tcBorders"])?;
    Some(group(tree, Some(own)))
}
