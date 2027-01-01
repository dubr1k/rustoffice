//! Таблицы и данные диаграмм в тексте.

use ro_calc::Value;
use ro_charts::Chart;
use ro_charts::DataCell;
use ro_manuscript::{
    Align, Block, Cell, Edge, Merge, Paragraph, ParagraphLook, Piece, Row, Stroke, Table, TextLook,
    VerticalAlign,
};
use ro_shapes::Dash;

use super::Writer;
use super::looks::{self, twips};
use crate::draw::Anchor;
use crate::edit::Spot;
use crate::table::{self, Content};
use crate::text;

/// Больше столбцов Word не принимает.
const MAX_COLUMNS: u32 = 63;
const MAX_ROWS: u32 = 32_767;

fn edge(own: table::Stroke) -> Edge {
    Edge {
        stroke: match own.dash {
            Dash::Solid => Stroke::Single,
            Dash::Dot | Dash::SystemDot => Stroke::Dotted,
            _ => Stroke::Dashed,
        },
        width: (own.width * 8.0).round().clamp(2.0, 96.0) as u16,
        color: Some(own.color),
        space: 0,
    }
}

impl Writer<'_> {
    /// Таблица и её название, если оно показано.
    pub fn table(&mut self, id: u64) -> Option<(Option<Paragraph>, Table)> {
        let mut own = table::Table::read(self.file, id, &mut self.lost)?;
        let (rows, columns) = own.shown_bands(MAX_ROWS, MAX_COLUMNS);
        if columns.is_empty() || rows.is_empty() {
            return None;
        }
        let mut output = Table {
            widths: columns.iter().map(|at| twips(own.width(*at))).collect(),
            margins: Some([80, 80, 80, 80]),
            ..Table::default()
        };
        for row in &rows {
            let mut cells = Vec::new();
            for column in &columns {
                let area = own.area(*row, *column);
                let first = columns.iter().find(|own| area.has(*row, **own));
                if first != Some(column) {
                    // Эти столбцы заняла ячейка слева.
                    continue;
                }
                let across = columns.iter().filter(|own| area.has(*row, **own)).count();
                let top = rows.iter().find(|own| area.has(**own, *column));
                let merge = match area.rows.0 == area.rows.1 {
                    true => Merge::None,
                    false if top == Some(row) => Merge::Start,
                    false => Merge::Below,
                };
                let look = own.look(&mut self.texts, self.file, (*row, *column));
                let at = (area.rows.0, area.columns.0);
                let blocks = match merge {
                    Merge::Below => Vec::new(),
                    _ => self.cell(&own, Spot::Cell(id, at.0, at.1), &look),
                };
                let [left, top, right, bottom] =
                    own.strokes(*row, *column).map(|own| own.map(edge));
                cells.push(Cell {
                    columns: across.max(1),
                    merge,
                    edges: [top, right, bottom, left],
                    margins: [None; 4],
                    fill: look.fill.map(|own| own.flat()),
                    align: match look.anchor {
                        Anchor::Top => VerticalAlign::Top,
                        Anchor::Middle => VerticalAlign::Center,
                        Anchor::Bottom => VerticalAlign::Bottom,
                    },
                    blocks,
                });
            }
            output.rows.push(Row {
                cells,
                height: Some((twips(own.height(*row)), false)),
                is_heading: *row < own.header_rows,
            });
        }
        let name = (own.shows_name && !own.name.trim().is_empty()).then(|| {
            let mut paragraph = Paragraph::default();
            paragraph.look.align = Some(Align::Center);
            paragraph.look.keep_next = Some(true);
            paragraph.push(&own.name, &TextLook::default());
            paragraph
        });
        Some((name, output))
    }

    fn cell(&mut self, own: &table::Table, spot: Spot, look: &table::Look) -> Vec<Block> {
        let Spot::Cell(_, row, column) = spot else {
            return Vec::new();
        };
        let at = (row, column);
        let entry = own.cells.get(&at).copied().unwrap_or_default();
        let base = looks::letters(&look.letters, look.letters.size.unwrap_or(10.0));
        if let Content::Rich(_) = entry.content {
            let storage = own.storage(self.file, &entry);
            let mut blocks = self.story(storage);
            for block in &mut blocks {
                if let Block::Paragraph(own) = block {
                    under(own, &base);
                }
            }
            return blocks;
        }
        let value = own.value(&mut self.texts, self.file, &entry);
        let align = match (look.align, &value) {
            (Some(text::Align::Center), _) => Align::Center,
            (Some(text::Align::Right), _) => Align::End,
            (Some(text::Align::Justify), _) => Align::Justify,
            (Some(text::Align::Left), _) => Align::Start,
            // Без указания числа стоят справа, логические значения посередине.
            (_, Value::Number(_)) => Align::End,
            (_, Value::Bool(_)) => Align::Center,
            _ => Align::Start,
        };
        let mut paragraph = Paragraph {
            look: ParagraphLook {
                align: Some(align),
                before: Some(0),
                after: Some(0),
                ..ParagraphLook::default()
            },
            mark: base.clone(),
            origin: Some(self.spot(spot)),
            ..Paragraph::default()
        };
        paragraph.push(&own.shown(&mut self.texts, self.file, &entry), &base);
        vec![Block::Paragraph(paragraph)]
    }
}

/// Кладёт под оформление текста шрифт ячейки.
fn under(own: &mut Paragraph, base: &TextLook) {
    fn walk(pieces: &mut [Piece], base: &TextLook) {
        for piece in pieces {
            match piece {
                Piece::Text(_, look) | Piece::Note(_, look) => *look = look.over(base),
                Piece::Field(_, inner) | Piece::Link(_, inner) => walk(inner, base),
                _ => {}
            }
        }
    }
    // У абзаца со своим стилем шрифт уже есть.
    if own.style.is_none() {
        own.mark = own.mark.over(base);
        walk(&mut own.pieces, base);
    }
}

/// Данные диаграммы таблицей с тонкими линиями.
pub fn data(chart: &Chart) -> Option<Table> {
    /// Ширина страницы между обычными полями.
    const WIDTH: i32 = 9_000;
    let rows = chart.table();
    let count = rows.iter().map(Vec::len).max()?.min(MAX_COLUMNS as usize);
    if count == 0 {
        return None;
    }
    let line = Some(Edge {
        width: 4,
        color: Some([0xBF; 3]),
        ..Edge::default()
    });
    let rows = rows.iter().enumerate().map(|(index, row)| Row {
        cells: (0..count)
            .map(|at| {
                let (text, align) = match row.get(at) {
                    Some(DataCell::Number(own)) => (ro_calc::general_text(*own), Align::End),
                    Some(DataCell::Text(own)) => (own.clone(), Align::Start),
                    _ => (String::new(), Align::Start),
                };
                let mut paragraph = Paragraph::default();
                paragraph.look.align = Some(align);
                paragraph.push(&text, &TextLook::default());
                Cell {
                    columns: 1,
                    edges: [line; 4],
                    blocks: vec![Block::Paragraph(paragraph)],
                    ..Cell::default()
                }
            })
            .collect(),
        height: None,
        is_heading: index == 0,
    });
    Some(Table {
        rows: rows.collect(),
        widths: vec![WIDTH / count as i32; count],
        margins: Some([40, 80, 40, 80]),
        ..Table::default()
    })
}
