//! Таблица слайда. Стиль таблицы записывается прямо в ячейки.

use ro_codecs::xml::NodeId;
use ro_odf::Props;
use ro_odf::units::line as border;
use ro_slides::shapes::{Color, Dash, Fill, Line};
use ro_slides::{Anchor, Cell, EMU_PER_POINT, Row, Table};

use super::style::{Cloth, put};
use super::text::{Dress, plain};
use super::{Place, Reader};
use crate::units::emu;

/// Больше строк и столбцов на слайде не бывает.
const MAX_ROWS: usize = 1000;
const MAX_COLUMNS: usize = 256;
/// Поля ячейки LibreOffice, если они не заданы.
const INSETS: [(&str, i64); 4] = [
    ("fo:padding-left", 90_000),
    ("fo:padding-top", 45_000),
    ("fo:padding-right", 90_000),
    ("fo:padding-bottom", 45_000),
];

/// Какие части шаблона включены.
struct Parts {
    template: Vec<(String, String)>,
    has: [bool; 6],
}

impl Parts {
    /// Стили ячейки по возрастанию важности.
    fn of(&self, (row, column): (usize, usize), (rows, columns): (usize, usize)) -> Vec<&str> {
        let [
            first_row,
            last_row,
            first_column,
            last_column,
            bands,
            column_bands,
        ] = self.has;
        let odd = |at: usize, starts: bool| (at + usize::from(!starts)) % 2 == 1;
        let own = [
            ("body", true),
            ("even-columns", column_bands && odd(column, first_column)),
            ("odd-columns", column_bands && !odd(column, first_column)),
            ("even-rows", bands && !odd(row, first_row)),
            ("odd-rows", bands && odd(row, first_row)),
            ("first-column", first_column && column == 0),
            ("last-column", last_column && column + 1 == columns),
            ("last-row", last_row && row + 1 == rows),
            ("first-row", first_row && row == 0),
        ];
        let own = own.iter().filter(|(_, is_on)| *is_on);
        own.filter_map(|(part, _)| {
            let known = self.template.iter().find(|(name, _)| name == part);
            known.map(|(_, style)| style.as_str())
        })
        .collect()
    }
}

impl Reader<'_> {
    /// Таблица рамки шириной `width`.
    pub(super) fn table(&mut self, place: Place<'_>, node: NodeId, width: i64) -> Option<Table> {
        let part = place.part;
        let mut columns = Vec::new();
        self.columns(place, node, &mut columns);
        let mut rows = Vec::new();
        for child in part.elements(node) {
            match part.name(child) {
                ("table", "table-row") => rows.push(child),
                ("table", "table-header-rows" | "table-rows") => {
                    rows.extend(part.children(child, "table:table-row"));
                }
                _ => {}
            }
        }
        rows.truncate(MAX_ROWS);
        if columns.is_empty() || rows.is_empty() {
            return None;
        }
        let flags = [
            "table:use-first-row-styles",
            "table:use-last-row-styles",
            "table:use-first-column-styles",
            "table:use-last-column-styles",
            "table:use-banding-rows-styles",
            "table:use-banding-columns-styles",
        ];
        let parts = Parts {
            template: self.template(place, node),
            has: flags.map(|name| part.flag(node, name)),
        };
        // Столбцы без ширины делят остаток поровну.
        let known: i64 = columns.iter().flatten().sum();
        let empty = columns.iter().filter(|own| own.is_none()).count() as i64;
        let share = (width - known).max(0) / empty.max(1);
        let widths = columns.iter().map(|own| own.unwrap_or(share).max(1));
        let mut table = Table {
            widths: widths.collect(),
            ..Table::default()
        };
        let size = (rows.len(), table.widths.len());
        for (row, node) in rows.into_iter().enumerate() {
            let height = self.sized(place, node, "table-row", "style:row-height");
            let least = self.sized(place, node, "table-row", "style:min-row-height");
            table.rows.push(Row {
                source: None,
                height: height.or(least).unwrap_or(30 * EMU_PER_POINT).max(1),
                cells: self.cells(place, node, &parts, (row, size)),
            });
        }
        cover(&mut table);
        Some(table)
    }

    /// Стили частей таблицы из её шаблона.
    fn template(&self, place: Place<'_>, node: NodeId) -> Vec<(String, String)> {
        let name = place.part.attribute(node, "table:template-name");
        let name = name.unwrap_or_default();
        let styles = &self.file.styles;
        let scope = styles.common_scope();
        let part = styles.part(scope);
        let mut found = Vec::new();
        for section in part.children(part.root(), "office:styles") {
            for own in part.children(section, "table:table-template") {
                let title = part.attribute(own, "table:name");
                let title = title.or_else(|| part.attribute(own, "text:style-name"));
                if title.as_deref() != Some(name.as_str()) {
                    continue;
                }
                for inner in part.elements(own) {
                    let style = part.attribute(inner, "table:style-name");
                    let style = style.or_else(|| part.attribute(inner, "text:style-name"));
                    if let Some(style) = style {
                        found.push((part.name(inner).1.to_owned(), style));
                    }
                }
            }
        }
        found
    }

    fn columns(&self, place: Place<'_>, node: NodeId, output: &mut Vec<Option<i64>>) {
        let part = place.part;
        for child in part.elements(node) {
            match part.name(child) {
                ("table", "table-column") => {
                    let width = self.sized(place, child, "table-column", "style:column-width");
                    let count = part.number(child, "table:number-columns-repeated");
                    let free = MAX_COLUMNS - output.len();
                    let count = count.unwrap_or(1).clamp(1, MAX_COLUMNS as i64) as usize;
                    output.extend(std::iter::repeat_n(width, count.min(free)));
                }
                ("table", "table-columns" | "table-header-columns") => {
                    for own in part.children(child, "table:table-column") {
                        let width = self.sized(place, own, "table-column", "style:column-width");
                        if output.len() < MAX_COLUMNS {
                            output.push(width);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn sized(&self, place: Place<'_>, node: NodeId, family: &str, name: &str) -> Option<i64> {
        let style = place.part.attribute(node, "table:style-name")?;
        let look = self.file.styles.look(place.scope, family, Some(&style));
        look.get(family, name)
            .and_then(emu)
            .filter(|size| *size > 0)
    }

    fn cells(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        parts: &Parts,
        (row, size): (usize, (usize, usize)),
    ) -> Vec<Cell> {
        let part = place.part;
        let usual = part.attribute(node, "table:default-cell-style-name");
        let mut output = Vec::new();
        for child in part.elements(node) {
            let is_covered = part.is(child, "table:covered-table-cell");
            if !is_covered && !part.is(child, "table:table-cell") {
                continue;
            }
            let count = part.number(child, "table:number-columns-repeated");
            for _ in 0..count.unwrap_or(1).clamp(1, MAX_COLUMNS as i64) {
                if output.len() == size.1 {
                    return output;
                }
                let at = (row, output.len());
                let own = part.attribute(child, "table:style-name");
                let mut cell = self.cell(place, child, parts, (at, size, own.or(usual.clone())));
                if is_covered {
                    cell.text.clear();
                    cell.span = (1, 1);
                }
                output.push(cell);
            }
        }
        output.resize_with(size.1, || Cell::new(""));
        output
    }

    fn cell(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        parts: &Parts,
        (at, size, own): ((usize, usize), (usize, usize), Option<String>),
    ) -> Cell {
        let styles = &self.file.styles;
        let mut cloth = Cloth::default();
        if let Some(own) = styles.default("graphic") {
            cloth.lay(styles, own);
        }
        // Заливка и линии фигур к ячейкам не относятся.
        cloth.graphic.clear();
        for name in parts.of(at, size) {
            cloth.dress(styles, styles.common_scope(), "table-cell", name);
        }
        if let Some(name) = own {
            cloth.dress(styles, place.scope, "table-cell", &name);
        }
        // Одни программы пишут вид в свойства ячейки, другие — фигуры и абзаца.
        let mut look: Props = cloth.graphic.clone();
        let near = cloth
            .paragraph
            .iter()
            .filter(|(name, _)| name.starts_with("fo:border") || name.starts_with("fo:padding"));
        for (name, value) in near.chain(&cloth.cell) {
            put(&mut look, name, value);
        }
        if !look.contains_key("draw:fill")
            && let Some(back) = look.get("fo:background-color").cloned()
        {
            look.insert("draw:fill".to_owned(), "solid".to_owned());
            look.insert("draw:fill-color".to_owned(), back);
        }
        let fill = self.fill(place, &look);
        let get = |name: &str| look.get(name).map(String::as_str);
        let anchor = get("draw:textarea-vertical-align").or_else(|| get("style:vertical-align"));
        let span = |name: &str, limit: usize| {
            let own = place.part.number(node, name).unwrap_or(1);
            own.clamp(1, limit.max(1) as i64) as u32
        };
        let borders = ["left", "top", "right", "bottom"].map(|side| {
            let own = get(&format!("fo:border-{side}")).or_else(|| get("fo:border"))?;
            Some(edge(own))
        });
        let insets = INSETS.map(|(name, usual)| {
            let own = get(name).or_else(|| get("fo:padding")).and_then(emu);
            own.unwrap_or(usual).clamp(0, 51_206_400)
        });
        let base = [plain()];
        let dress = Dress {
            cloth: &|_| cloth.clone(),
            list: None,
            base: &base,
        };
        Cell {
            source: None,
            text: self.paragraphs(place, node, &dress),
            span: (
                span("table:number-columns-spanned", size.1 - at.1),
                span("table:number-rows-spanned", size.0 - at.0),
            ),
            is_covered: false,
            fill: Some(fill.unwrap_or(Fill::None)),
            borders: borders.map(|own| Some(own.unwrap_or_default())),
            anchor: match anchor {
                Some("middle") => Anchor::Middle,
                Some("bottom") => Anchor::Bottom,
                _ => Anchor::Top,
            },
            insets,
        }
    }
}

fn edge(text: &str) -> Line {
    let Some((width, stroke, color)) = border(text) else {
        return Line::default();
    };
    if stroke == "none" || stroke == "hidden" || width <= 0.0 {
        return Line::default();
    }
    Line {
        fill: Fill::Solid(Color::rgb(color.unwrap_or_default())),
        width: ((width * EMU_PER_POINT as f64).round() as i64).clamp(1, 20_116_800),
        dash: match stroke.as_str() {
            "dashed" => Dash::Dash,
            "dotted" => Dash::SystemDot,
            _ => Dash::Solid,
        },
        ..Line::default()
    }
}

/// Закрывает ячейки под объединёнными. Пересечения объединений отбрасываются.
fn cover(table: &mut Table) {
    let (rows, columns) = (table.rows.len(), table.widths.len());
    let mut taken = vec![vec![false; columns]; rows];
    for row in 0..rows {
        for column in 0..columns {
            if taken[row][column] {
                continue;
            }
            let (wide, tall) = table.rows[row].cells[column].span;
            let right = (column + wide as usize).min(columns);
            let bottom = (row + tall as usize).min(rows);
            let is_free = taken[row..bottom]
                .iter()
                .all(|line| line[column..right].iter().all(|is_taken| !is_taken));
            if !is_free {
                table.rows[row].cells[column].span = (1, 1);
                continue;
            }
            table.rows[row].cells[column].span = ((right - column) as u32, (bottom - row) as u32);
            for (line, taken) in table.rows[row..bottom]
                .iter_mut()
                .zip(&mut taken[row..bottom])
            {
                taken[column..right].fill(true);
                for cell in &mut line.cells[column..right] {
                    cell.is_covered = true;
                }
            }
            for (down, line) in table.rows[row..bottom].iter_mut().enumerate() {
                for (across, cell) in line.cells[column..right].iter_mut().enumerate() {
                    if (down, across) == (0, 0) {
                        cell.is_covered = false;
                        continue;
                    }
                    cell.text.clear();
                    cell.span = (
                        if across == 0 {
                            (right - column) as u32
                        } else {
                            0
                        },
                        if down == 0 { (bottom - row) as u32 } else { 0 },
                    );
                }
            }
        }
    }
}
