//! Таблицы.

use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_manuscript::{Align, Block, Cell, MAX_DEPTH, Merge, Row, Table, VerticalAlign};
use ro_odf::Part;
use ro_odf::units::{color, percent, twips};

use super::{Place, Reader, look};

/// Столбцов у таблицы Word не больше 63, строк — сколько поместится в файл.
const MAX_COLUMNS: usize = 63;
const MAX_ROWS: usize = 32_767;
/// Ширина текста A4 с обычными полями: доли столбцов считаются от неё.
const USUAL_WIDTH: i32 = 9638;

struct Grid {
    table: Table,
    /// Сколько ещё строк занимает ячейка сверху в каждом столбце.
    pending: Vec<usize>,
    /// Ячейка без своего стиля наследует стиль строки, затем столбца.
    column_styles: Vec<Option<Arc<str>>>,
}

impl Reader<'_> {
    fn repeats(&mut self, part: &Part, node: NodeId, key: &str, available: usize) -> usize {
        let count = part
            .attribute(node, key)
            .map_or(Some(1), |raw| raw.trim().parse::<usize>().ok());
        match count {
            Some(count) if (1..=available).contains(&count) => count,
            _ => {
                self.table_budget.reject();
                0
            }
        }
    }

    pub(super) fn table(&mut self, place: Place<'_>, node: NodeId, blocks: &mut Vec<Block>) {
        if place.depth > MAX_DEPTH || self.table_budget.exceeded() {
            return;
        }
        let part = place.part;
        let sheet = &self.file.styles;
        let name = part.attribute(node, "table:style-name");
        let own = sheet.look(place.scope, "table", name.as_deref());
        let length = |name: &str| own.get("table", name).and_then(twips);
        let mut grid = Grid {
            table: Table {
                align: own.get("table", "table:align").and_then(look::align),
                indent: length("fo:margin-left").unwrap_or_default(),
                margins: Some([0; 4]),
                ..Table::default()
            },
            pending: Vec::new(),
            column_styles: Vec::new(),
        };
        // Отступ слева у таблицы по центру или по правому краю не действует.
        if matches!(grid.table.align, Some(Align::Center | Align::End)) {
            grid.table.indent = 0;
        }
        let whole = length("style:width").unwrap_or(USUAL_WIDTH);
        self.table_columns(place, node, whole, &mut grid);
        self.rows(place, node, false, &mut grid);
        let mut table = grid.table;
        let columns = table
            .rows
            .iter()
            .map(|row| row.cells.iter().map(|cell| cell.columns).sum())
            .max()
            .unwrap_or(0);
        table.widths.resize(columns, whole / columns.max(1) as i32);
        if columns > 0 {
            blocks.push(Block::Table(table));
        }
    }

    /// Столбцы могут лежать в группах и в заголовке.
    fn table_columns(&self, place: Place<'_>, node: NodeId, whole: i32, grid: &mut Grid) {
        let part = place.part;
        let mut shares = Vec::new();
        for child in part.descendants(node) {
            // У вложенных таблиц свои столбцы.
            if part.is(child, "table:table-row") {
                break;
            }
            if !part.is(child, "table:table-column") {
                continue;
            }
            let name = part.attribute(child, "table:style-name");
            let own = self
                .file
                .styles
                .look(place.scope, "table-column", name.as_deref());
            let width = own
                .get("table-column", "style:column-width")
                .and_then(twips);
            let share = own
                .get("table-column", "style:rel-column-width")
                .and_then(|text| text.trim_end_matches('*').parse::<f64>().ok());
            let count = part.number(child, "table:number-columns-repeated");
            let style = part
                .attribute(child, "table:default-cell-style-name")
                .map(Arc::from);
            for _ in 0..count.unwrap_or(1).clamp(1, MAX_COLUMNS as i64) {
                if shares.len() < MAX_COLUMNS {
                    shares.push((width, share));
                    grid.column_styles.push(style.clone());
                }
            }
        }
        let total: f64 = shares.iter().filter_map(|(_, share)| *share).sum();
        let count = shares.len().max(1) as i32;
        grid.table
            .widths
            .extend(shares.into_iter().map(|(width, share)| {
                let part = share.map(|share| (f64::from(whole) * share / total.max(1.0)) as i32);
                width.or(part).unwrap_or(whole / count).max(1)
            }));
    }

    fn rows(&mut self, place: Place<'_>, node: NodeId, is_heading: bool, grid: &mut Grid) {
        let part = place.part;
        if place.depth > MAX_DEPTH * 2 {
            return;
        }
        for child in part.elements(node) {
            match part.name(child) {
                ("table", "table-header-rows") => self.rows(place.inside(), child, true, grid),
                ("table", "table-rows" | "table-row-group") => {
                    self.rows(place.inside(), child, is_heading, grid);
                }
                ("table", "table-row") => {
                    let count = self.repeats(
                        part,
                        child,
                        "table:number-rows-repeated",
                        MAX_ROWS - grid.table.rows.len(),
                    );
                    for _ in 0..count {
                        if !self.table_budget.charge(size_of::<Row>()) {
                            return;
                        }
                        // Соседние строки по-разному продолжают объединения сверху.
                        let row = self.row(place, child, is_heading, grid);
                        grid.table.rows.push(row);
                    }
                }
                _ => {}
            }
        }
    }

    fn row(&mut self, place: Place<'_>, node: NodeId, is_heading: bool, grid: &mut Grid) -> Row {
        let part = place.part;
        let name = part.attribute(node, "table:style-name");
        let own = self
            .file
            .styles
            .look(place.scope, "table-row", name.as_deref());
        let height = |name: &str| own.get("table-row", name).and_then(twips);
        let exact = height("style:row-height").map(|height| (height, true));
        let mut row = Row {
            is_heading,
            height: exact.or_else(|| height("style:min-row-height").map(|height| (height, false))),
            ..Row::default()
        };
        let mut column = 0;
        let mut skip = 0;
        let row_style = part.attribute(node, "table:default-cell-style-name");
        for child in part.elements(node) {
            let is_covered = part.is(child, "table:covered-table-cell");
            if !is_covered && !part.is(child, "table:table-cell") {
                continue;
            }
            let repeated = self.repeats(
                part,
                child,
                "table:number-columns-repeated",
                MAX_COLUMNS - column,
            );
            for _ in 0..repeated {
                if is_covered && skip > 0 {
                    // Продолжение ячейки слева, оно уже посчитано.
                    skip -= 1;
                    column += 1;
                    continue;
                }
                let cell = self.cell(place, child, column, row_style.as_deref(), grid);
                if !self.table_budget.cell(&cell) {
                    return row;
                }
                column += 1;
                skip = cell.columns.saturating_sub(1);
                row.cells.push(cell);
            }
        }
        row
    }

    fn cell(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        column: usize,
        row_style: Option<&str>,
        grid: &mut Grid,
    ) -> Cell {
        let part = place.part;
        let span = |name: &str| part.number(node, name).unwrap_or(1).max(1) as usize;
        grid.pending.resize(MAX_COLUMNS + 1, 0);
        let mut cell = Cell {
            columns: 1,
            ..Cell::default()
        };
        if part.is(node, "table:covered-table-cell") {
            if grid.pending[column] > 0 {
                grid.pending[column] -= 1;
                cell.merge = Merge::Below;
                cell.columns = self.above(grid, column);
            }
            return cell;
        }
        cell.columns = span("table:number-columns-spanned").min(MAX_COLUMNS - column);
        let rows = span("table:number-rows-spanned").min(MAX_ROWS);
        grid.pending[column] = rows - 1;
        if rows > 1 {
            cell.merge = Merge::Start;
        }
        let name = part.attribute(node, "table:style-name");
        let style = name
            .as_deref()
            .or(row_style)
            .or_else(|| grid.column_styles.get(column).and_then(Option::as_deref));
        let look = self.file.styles.look(place.scope, "table-cell", style);
        if let Some(props) = look.group("table-cell") {
            cell.edges = look::edges(props);
            cell.fill = props
                .get("fo:background-color")
                .and_then(|text| color(text));
            cell.align = match props.get("style:vertical-align").map(String::as_str) {
                Some("middle") => VerticalAlign::Center,
                Some("bottom") => VerticalAlign::Bottom,
                _ => VerticalAlign::Top,
            };
            cell.margins = ["top", "right", "bottom", "left"].map(|side| {
                let own = props.get(&format!("fo:padding-{side}"));
                let own = own.or_else(|| props.get("fo:padding"));
                own.and_then(|size| match percent(size) {
                    Some(_) => None,
                    None => twips(size).map(|width| width.max(0)),
                })
            });
        }
        self.flow(place.inside(), node, &mut cell.blocks);
        self.saved_value(part, node, &mut cell.blocks);
        cell
    }

    /// Ширина ячейки, которая продолжается сверху.
    fn above(&self, grid: &Grid, column: usize) -> usize {
        let row = grid.table.rows.last();
        let mut place = 0;
        for cell in row.iter().flat_map(|row| &row.cells) {
            if place == column {
                return cell.columns;
            }
            place += cell.columns;
        }
        1
    }
}
