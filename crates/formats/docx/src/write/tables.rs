//! Вставка и удаление таблиц, строк и столбцов. Соседние ячейки остаются на месте
//! вместе с неизвестными свойствами и закладками.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::ns;
use ro_writer::{CellArea, Document, Place, Table, TableLine};

use super::edits::Edits;
use super::metrics::update;
use super::properties::Properties;
use crate::DocxError;
use crate::read::grid::{GridCell, Merge, row_cells};
use crate::source::{Source, SourceTable};

/// Готовые абзацы новых ячеек: строка и столбец модели.
type Cells = BTreeMap<(u32, u32), String>;

/// Куда переехали строки и столбцы исходных таблиц.
pub(super) struct Tables<'a> {
    document: &'a Document,
    /// Для исходной таблицы: её номер в модели, места строк и столбцов.
    moves: HashMap<u32, (u32, [HashMap<u32, u32>; 2])>,
    cells: BTreeMap<u32, Cells>,
    /// Ячейки, абзацы которых правятся на своих местах.
    homes: HashSet<Place>,
    /// Первый и следующий за последним абзац каждой таблицы модели.
    ranges: Vec<Range<usize>>,
}

impl<'a> Tables<'a> {
    pub fn new(source: &Source, document: &'a Document) -> Self {
        let index = |lines: &[TableLine]| {
            let known = lines.iter().enumerate();
            known
                .filter_map(|(at, line)| Some((line.origin?, at as u32)))
                .collect()
        };
        let moves = document
            .tables
            .iter()
            .enumerate()
            .filter_map(|(at, table)| {
                let lines = [index(&table.row_lines), index(&table.column_lines)];
                Some((table.origin?, (at as u32, lines)))
            })
            .collect();
        let mut tables = Self {
            document,
            moves,
            cells: BTreeMap::new(),
            homes: HashSet::new(),
            ranges: vec![0..0; document.tables.len()],
        };
        for (index, paragraph) in document.paragraphs().iter().enumerate() {
            if let Place::Cell { table, .. } = paragraph.place
                && let Some(range) = tables.ranges.get_mut(table as usize)
            {
                let start = if range.end == 0 { index } else { range.start };
                *range = start..index + 1;
            }
        }
        let places = source.paragraphs.iter().map(|known| known.place);
        tables.homes = places.filter_map(|place| tables.moved(place)).collect();
        tables
    }

    /// Нынешнее место исходного абзаца. `None` — его ряд удалён.
    pub fn moved(&self, place: Place) -> Option<Place> {
        let Place::Cell { table, row, column } = place else {
            return Some(place);
        };
        let (table, [rows, columns]) = self.moves.get(&table)?;
        Some(Place::Cell {
            table: *table,
            row: *rows.get(&row)?,
            column: *columns.get(&column)?,
        })
    }

    /// Забирает абзац новой ячейки. Абзац существующей возвращает обратно.
    pub fn take(&mut self, place: Place, xml: String) -> Option<String> {
        let Place::Cell { table, row, column } = place else {
            return Some(xml);
        };
        if self.homes.contains(&place) {
            return Some(xml);
        }
        let cells = self.cells.entry(table).or_default();
        cells.entry((row, column)).or_default().push_str(&xml);
        None
    }

    /// Номер таблицы модели в исходном файле.
    pub fn source(&self, table: u32) -> Option<usize> {
        let table = self.document.tables.get(table as usize)?;
        table.origin.map(|origin| origin as usize)
    }

    /// Абзацы таблицы модели, в том числе из вложенных в неё.
    pub fn range(&self, table: usize) -> Range<usize> {
        self.ranges.get(table).cloned().unwrap_or_default()
    }

    /// Номер и текст новой таблицы, если абзац в ней последний. К этому
    /// времени собраны абзацы и таблицы всех её ячеек.
    pub fn finished(&self, index: usize, prefix: &str) -> Option<(usize, String)> {
        let Place::Cell { table: own, .. } = self.document.paragraphs().get(index)?.place else {
            return None;
        };
        let number = own as usize;
        let table = self.document.tables.get(number)?;
        if table.origin.is_some() || self.range(number).end != index + 1 {
            return None;
        }
        Some((number, whole(table, self.cells.get(&own)?, prefix)))
    }

    pub fn write(&self, source: &Source, prefix: &str, edits: &mut Edits) -> Result<(), DocxError> {
        let empty = Cells::new();
        for (index, known) in source.tables.iter().enumerate() {
            let node = known.node;
            let number = self.moves.get(&(index as u32)).map(|(number, _)| *number);
            let Some(number) = number else {
                edits.delete(source.tree.span(node));
                continue;
            };
            let table = &self.document.tables[number as usize];
            super::borders::write(&source.tree, node, table, edits)?;
            super::headings::write(&source.tree, node, prefix, table, edits);
            let rows = source.tree.children_named(node, ns::WORD, "tr").count();
            if is_same(&table.row_lines, rows)
                && is_same(&table.column_lines, known.widths.len())
                && table.spans == known.spans
                && table.edges.vertical.is_empty()
            {
                continue;
            }
            // Защищённую таблицу модель не перестраивает.
            if table.protected_structure {
                continue;
            }
            let cells = self.cells.get(&number).unwrap_or(&empty);
            Grid::new(&source.tree, prefix, known, table, cells)?.write(edits)?;
        }
        Ok(())
    }
}

fn vertical(table: &Table, area: &CellArea) -> Option<&'static str> {
    use ro_writer::CellAlign;
    Some(
        match table.edges.vertical.get(&area.row)?.get(&area.column)? {
            CellAlign::Top => "top",
            CellAlign::Center => "center",
            CellAlign::Bottom => "bottom",
        },
    )
}

/// Новая таблица. Ширины закреплены: Word не подгоняет их
/// под содержимое, и вид совпадает с окном.
fn whole(table: &Table, cells: &Cells, prefix: &str) -> String {
    let (p, declared) = match prefix {
        "" => ("w:", format!(" xmlns:w=\"{}\"", ns::WORD)),
        prefix => (prefix, String::new()),
    };
    let total: u32 = table.widths.iter().sum();
    let borders = super::borders::lines(p, table);
    // У Word без стиля таблицы поля по умолчанию меньше, чем в Writer.
    // Сохраняем размеры модели явно, в порядке сторон элемента tblCellMar.
    let [left, top, right, bottom] = table.margins.0;
    let columns: String = table
        .widths
        .iter()
        .map(|width| format!("<{p}gridCol {p}w=\"{width}\"/>"))
        .collect();
    let mut output = format!(
        "<{p}tbl{declared}><{p}tblPr><{p}tblW {p}w=\"{total}\" {p}type=\"dxa\"/>\
         <{p}tblBorders>{borders}</{p}tblBorders><{p}tblLayout {p}type=\"fixed\"/>\
         <{p}tblCellMar><{p}top {p}w=\"{top}\" {p}type=\"dxa\"/><{p}left {p}w=\"{left}\" {p}type=\"dxa\"/>\
         <{p}bottom {p}w=\"{bottom}\" {p}type=\"dxa\"/><{p}right {p}w=\"{right}\" {p}type=\"dxa\"/></{p}tblCellMar></{p}tblPr>\
         <{p}tblGrid>{columns}</{p}tblGrid>"
    );
    let blank = format!("<{p}p/>");
    for (row, areas) in table.layout().iter().enumerate() {
        output.push_str(&format!("<{p}tr>"));
        if table.row_lines.get(row).is_some_and(|line| line.is_heading) {
            output.push_str(&super::headings::properties(p));
        }
        for area in areas {
            let width = width_of(&table.widths, area.column, area.columns);
            let span = match area.columns {
                1 => String::new(),
                columns => format!("<{p}gridSpan {p}val=\"{columns}\"/>"),
            };
            let is_first = area.row as usize == row;
            let merge = match (area.rows, is_first) {
                (1, _) => String::new(),
                (_, true) => format!("<{p}vMerge {p}val=\"restart\"/>"),
                (_, false) => format!("<{p}vMerge {p}val=\"continue\"/>"),
            };
            let align = vertical(table, area)
                .map(|v| format!(r#"<{p}vAlign {p}val="{v}"/>"#))
                .unwrap_or_default();
            let content = cells.get(&(area.row, area.column));
            let content = content.filter(|_| is_first).unwrap_or(&blank);
            output.push_str(&format!(
                "<{p}tc><{p}tcPr><{p}tcW {p}w=\"{width}\" {p}type=\"dxa\"/>{span}{merge}{align}</{p}tcPr>{content}</{p}tc>"
            ));
        }
        output.push_str(&format!("</{p}tr>"));
    }
    output.push_str(&format!("</{p}tbl>"));
    output
}

/// Все исходные ряды на своих местах.
fn is_same(lines: &[TableLine], count: usize) -> bool {
    let mut known = lines.iter().enumerate();
    lines.len() == count && known.all(|(at, line)| line.origin == Some(at as u32))
}

fn unsupported() -> DocxError {
    DocxError::Unsupported(Phrase::new("сложная сетка таблицы", "complex table grid"))
}

/// Ширина нескольких столбцов подряд.
fn width_of(widths: &[u32], first: u32, count: u32) -> u32 {
    let first = first as usize;
    let inside = widths.get(first..first + count as usize);
    inside.unwrap_or_default().iter().sum()
}

struct Grid<'a> {
    tree: &'a XmlTree,
    prefix: &'a str,
    table: &'a Table,
    /// Исходные ширины столбцов.
    widths: &'a [u32],
    layout: Vec<Vec<CellArea>>,
    columns: Vec<NodeId>,
    /// Нынешнее место каждого исходного столбца.
    places: Vec<Option<u32>>,
    rows: Vec<(NodeId, Vec<GridCell>)>,
    cells: &'a Cells,
}

impl<'a> Grid<'a> {
    fn new(
        tree: &'a XmlTree,
        prefix: &'a str,
        known: &'a SourceTable,
        table: &'a Table,
        cells: &'a Cells,
    ) -> Result<Self, DocxError> {
        let grid = tree.child(known.node, ns::WORD, "tblGrid");
        let grid = grid.ok_or_else(unsupported)?;
        let columns: Vec<NodeId> = tree.children_named(grid, ns::WORD, "gridCol").collect();
        let mut places = vec![None; columns.len()];
        for (at, line) in table.column_lines.iter().enumerate() {
            if let Some(origin) = line.origin {
                *places.get_mut(origin as usize).ok_or_else(unsupported)? = Some(at as u32);
            }
        }
        let rows = tree.children_named(known.node, ns::WORD, "tr");
        Ok(Self {
            tree,
            prefix,
            table,
            widths: &known.widths,
            layout: table.layout(),
            columns,
            places,
            rows: rows.map(|row| (row, row_cells(tree, row))).collect(),
            cells,
        })
    }

    fn write(&self, edits: &mut Edits) -> Result<(), DocxError> {
        let table = self.table;
        self.line(edits, &table.column_lines, &self.columns, |at, near| {
            let width = table.widths[at as usize].to_string();
            let name = self.tree.local_name(near);
            Ok(update(self.tree, Some(near), name, &[("w", Some(width))]))
        })?;
        let rows: Vec<NodeId> = self.rows.iter().map(|(row, _)| *row).collect();
        self.line(edits, &table.row_lines, &rows, |at, _| self.row(at))?;
        for (at, line) in table.row_lines.iter().enumerate() {
            if let Some(origin) = line.origin {
                self.known_row(at as u32, origin as usize, edits)?;
            }
        }
        Ok(())
    }

    /// Удаляет исчезнувшие узлы ряда и ставит новые рядом с оставшимися.
    fn line(
        &self,
        edits: &mut Edits,
        lines: &[TableLine],
        nodes: &[NodeId],
        create: impl Fn(u32, NodeId) -> Result<String, DocxError>,
    ) -> Result<(), DocxError> {
        let first = nodes.first().ok_or_else(unsupported)?;
        let mut place = self.tree.span(*first).start;
        let mut kept = vec![false; nodes.len()];
        for (at, line) in lines.iter().enumerate() {
            let near = line.source().and_then(|at| nodes.get(at as usize));
            let near = near.ok_or_else(unsupported)?;
            if let Some(origin) = line.origin {
                place = self.tree.span(*near).end;
                kept[origin as usize] = true;
            } else {
                edits.insert(place, create(at as u32, *near)?);
            }
        }
        for (node, _) in nodes.iter().zip(kept).filter(|(_, kept)| !kept) {
            edits.delete(self.tree.span(*node));
        }
        Ok(())
    }

    /// Правит ячейки сохранившейся строки. Ячейку файла получает та область,
    /// в которой оказался её первый уцелевший столбец.
    fn known_row(&self, row: u32, origin: usize, edits: &mut Edits) -> Result<(), DocxError> {
        let (_, known) = self.rows.get(origin).ok_or_else(unsupported)?;
        let first = known.first().ok_or_else(unsupported)?;
        let mut place = self.tree.span(first.node).start;
        let start = |cell: &GridCell| {
            let columns = cell.column..cell.column + cell.columns;
            columns
                .filter_map(|column| self.places.get(column as usize).copied()?)
                .next()
        };
        let mut rest = known.iter().peekable();
        for area in &self.layout[row as usize] {
            let end = area.column + area.columns;
            let mut own = None;
            while let Some(cell) = rest.next_if(|cell| start(cell).is_none_or(|at| at < end)) {
                if own.is_none() && start(cell).is_some() {
                    own = Some(cell);
                } else {
                    edits.delete(self.tree.span(cell.node));
                }
            }
            match own {
                Some(cell) => {
                    place = self.tree.span(cell.node).end;
                    self.update(cell, row, origin, area, edits)?;
                }
                None => edits.insert(place, self.create(known, row, area)?),
            }
        }
        for cell in rest {
            edits.delete(self.tree.span(cell.node));
        }
        Ok(())
    }

    /// Меняет ячейку файла, только если изменились её границы.
    fn update(
        &self,
        cell: &GridCell,
        row: u32,
        origin: usize,
        area: &CellArea,
        edits: &mut Edits,
    ) -> Result<(), DocxError> {
        let tree = self.tree;
        let continues = area.row < row;
        let is_same_width = cell.columns == area.columns
            && (0..cell.columns).all(|step| {
                let place = self.places.get((cell.column + step) as usize);
                place.copied().flatten() == Some(area.column + step)
            });
        let is_same_merge = match cell.merge {
            Merge::Continue => continues,
            Merge::None => !continues && area.rows == 1,
            // Начало без продолжения Word показывает обычной ячейкой.
            Merge::Start => !continues && (area.rows > 1 || !self.is_continued(cell, origin)),
        };
        let inner = tree.inner(cell.node).ok_or_else(unsupported)?;
        if !is_same_width || !is_same_merge || vertical(self.table, area).is_some() {
            let xml = self.properties(cell, row, area, false);
            match tree.child(cell.node, ns::WORD, "tcPr") {
                Some(node) => edits.replace(tree.span(node), xml),
                None => edits.insert(inner.start, xml),
            }
        }
        let was_hidden = cell.merge == Merge::Continue;
        if continues {
            if !was_hidden {
                edits.insert(inner.end, self.blank(cell));
            }
            return Ok(());
        }
        let place = self.places.get(cell.column as usize).copied().flatten();
        if !was_hidden && place == Some(area.column) {
            return Ok(());
        }
        // Абзацы видимой ячейки уже переехали, скрытые модель не знает.
        if was_hidden {
            for paragraph in tree.children_named(cell.node, ns::WORD, "p") {
                edits.delete(tree.span(paragraph));
            }
        }
        edits.insert(inner.end, self.content(area)?);
        Ok(())
    }

    fn is_continued(&self, cell: &GridCell, origin: usize) -> bool {
        let next = self.rows.get(origin + 1);
        next.is_some_and(|(_, cells)| {
            let mut cells = cells.iter();
            cells.any(|below| below.column == cell.column && below.merge == Merge::Continue)
        })
    }

    fn content(&self, area: &CellArea) -> Result<&str, DocxError> {
        let content = self.cells.get(&(area.row, area.column));
        content.map(String::as_str).ok_or_else(unsupported)
    }

    /// Пустой абзац продолжения. Размер шрифта и интервалы образца не дают
    /// строке стать выше.
    fn blank(&self, near: &GridCell) -> String {
        let (tree, p) = (self.tree, self.prefix);
        let paragraph = tree.child(near.node, ns::WORD, "p");
        let node = paragraph.and_then(|node| tree.child(node, ns::WORD, "pPr"));
        let mut properties = Properties::paragraph(tree, p, node);
        properties.forget_identity(tree, node);
        properties.retain(&["spacing", "rPr"]);
        format!("<{p}p>{}</{p}p>", properties.to_xml())
    }

    /// Свойства ячейки с новыми границами.
    fn properties(&self, near: &GridCell, row: u32, area: &CellArea, is_new: bool) -> String {
        let tree = self.tree;
        let node = tree.child(near.node, ns::WORD, "tcPr");
        let mut properties = Properties::cell(tree, self.prefix, node);
        if is_new {
            properties.remove("cnfStyle");
        }
        let width = node.and_then(|node| tree.child(node, ns::WORD, "tcW"));
        if let Some(width) = width {
            let old = width_of(self.widths, near.column, near.columns);
            let new = width_of(&self.table.widths, area.column, area.columns);
            if let Some(value) = resized(tree, width, old, new) {
                let xml = update(tree, Some(width), "tcW", &[("w", Some(value))]);
                properties.set("tcW", xml);
            }
        }
        // Атрибутам нужен префикс, даже если у документа его нет.
        let element = |name: &str, value: &str| match self.prefix {
            "" => update(tree, None, name, &[("val", Some(value.to_owned()))]),
            p => format!("<{p}{name} {p}val=\"{value}\"/>"),
        };
        if let Some(value) = vertical(self.table, area) {
            properties.set("vAlign", element("vAlign", value));
        }
        properties.remove("gridSpan");
        if area.columns > 1 {
            properties.set("gridSpan", element("gridSpan", &area.columns.to_string()));
        }
        properties.remove("vMerge");
        if area.rows > 1 {
            let value = if area.row == row {
                "restart"
            } else {
                "continue"
            };
            properties.set("vMerge", element("vMerge", value));
        }
        properties.to_xml()
    }

    fn row(&self, at: u32) -> Result<String, DocxError> {
        let tree = self.tree;
        let lines = &self.table.row_lines;
        let source = lines[at as usize].source().ok_or_else(unsupported)?;
        let (row, cells) = self.rows.get(source as usize).ok_or_else(unsupported)?;
        let is_heading = lines[at as usize].is_heading;
        let mut output = self.opened(*row, &["paraId", "textId"]);
        let has_own = tree.child(*row, ns::WORD, "trPr").is_some();
        for node in tree.elements(*row) {
            match tree.local_name(node) {
                "tc" => {}
                "trPr" => output.push_str(&self.row_properties(node, is_heading)?),
                _ => output.push_str(tree.raw(node)),
            }
        }
        if is_heading && !has_own {
            output.push_str(&super::headings::properties(self.prefix));
        }
        for area in &self.layout[at as usize] {
            output.push_str(&self.create(cells, at, area)?);
        }
        output.push_str(&format!("</{}>", tree.qualified_name(*row)));
        Ok(output)
    }

    /// Новая ячейка со свойствами образца из той же строки файла.
    fn create(&self, known: &[GridCell], row: u32, area: &CellArea) -> Result<String, DocxError> {
        let line = self.table.column_lines.get(area.column as usize);
        let column = line.and_then(|line| line.source());
        let column = column.ok_or_else(unsupported)?;
        let near = known.iter().rfind(|cell| cell.column <= column);
        let near = near.ok_or_else(unsupported)?;
        let mut output = self.opened(near.node, &["id"]);
        output.push_str(&self.properties(near, row, area, true));
        if area.row == row {
            output.push_str(self.content(area)?);
        } else {
            output.push_str(&self.blank(near));
        }
        output.push_str(&format!("</{}>", self.tree.qualified_name(near.node)));
        Ok(output)
    }

    /// Открывающий тег без собственных номеров образца.
    fn opened(&self, node: NodeId, forgotten: &[&str]) -> String {
        let tree = self.tree;
        let tag = tree.open_tag(node);
        let mut output = tree.source()[tag.clone()].to_owned();
        for attribute in tree.attributes(node).iter().rev() {
            if forgotten.contains(&attribute.local) {
                let range = &attribute.full_range;
                output.replace_range(range.start - tag.start..range.end - tag.start, "");
            }
        }
        output
    }

    /// Свойства новой строки по образцу соседней.
    fn row_properties(&self, node: NodeId, is_heading: bool) -> Result<String, DocxError> {
        let tree = self.tree;
        let names = ["cnfStyle", "tblHeader"];
        let mut patch = Patch::new();
        if is_heading {
            match super::headings::place(tree, node) {
                Some(at) => patch.insert(at, super::headings::mark(self.prefix)),
                None => return Ok(super::headings::properties(self.prefix)),
            }
        }
        for child in tree.elements(node) {
            if tree.namespace(child) == ns::WORD && names.contains(&tree.local_name(child)) {
                patch.delete(tree.span(child));
            }
        }
        patch
            .apply_within(tree.source(), tree.span(node))
            .map_err(|error| {
                DocxError::Package(ro_opc::OpcError::Patch {
                    part: "document.xml".into(),
                    error,
                })
            })
    }
}

/// Новое значение `w:tcW` в прежних единицах. Автоматическая ширина остаётся.
fn resized(tree: &XmlTree, node: NodeId, old: u32, new: u32) -> Option<String> {
    let known = tree.attribute_ns(node, ns::WORD, "w").unwrap_or_default();
    let is_share = known.ends_with('%');
    match tree.attribute_ns(node, ns::WORD, "type").as_deref() {
        Some("auto" | "nil") => None,
        Some("pct") => {
            let value: f64 = known.trim_end_matches('%').parse().ok()?;
            let value = value * f64::from(new) / f64::from(old.max(1));
            Some(match is_share {
                true => format!("{value:.2}%"),
                false => format!("{value:.0}"),
            })
        }
        _ => Some(new.to_string()),
    }
}
