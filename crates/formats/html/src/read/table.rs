//! Таблица страницы.

use ro_excerpt::{Block, Cell, Look, Paragraph, Table};

use super::{MAX_DEPTH, Place, Reader, change, css};

/// Шире и выше не объединяет ни одна программа.
const MAX_SPAN: u32 = 16_384;

impl Reader<'_> {
    pub(super) fn table(&mut self, id: usize, place: &Place, depth: usize) -> Table {
        let mut table = Table::default();
        // Таблица не продолжает пункт, внутри которого стоит.
        let place = Place {
            list: None,
            ..place.clone()
        };
        let item = self.item.take();
        self.rows(id, &place, depth, &mut table);
        self.item = item;
        table
    }

    fn rows(&mut self, id: usize, place: &Place, depth: usize, output: &mut Table) {
        if depth > MAX_DEPTH {
            return;
        }
        for child in &self.nodes[id].children {
            let node = &self.nodes[*child];
            match node.tag() {
                "thead" | "tbody" | "tfoot" => self.rows(*child, place, depth + 1, output),
                "tr" => {
                    let (class, own) = (node.attribute("class"), node.attribute("style"));
                    let style = self.sheet.style("tr", class, own);
                    if style.is_hidden {
                        continue;
                    }
                    let mut inner = place.clone();
                    change(&mut inner, node, &style);
                    let cells = &node.children;
                    let cells = cells.iter().filter_map(|cell| {
                        matches!(self.nodes[*cell].tag(), "td" | "th").then_some(*cell)
                    });
                    let cells: Vec<usize> = cells.collect();
                    let row = cells.into_iter().map(|cell| self.cell(cell, &inner, depth));
                    output.rows.push(row.collect());
                }
                _ => {}
            }
        }
    }

    fn cell(&mut self, id: usize, place: &Place, depth: usize) -> Cell {
        let node = &self.nodes[id];
        let (class, own) = (node.attribute("class"), node.attribute("style"));
        let style = self.sheet.style(node.tag(), class, own);
        let mut inner = place.clone();
        // Заливка строки видна в её ячейках.
        let row = inner.look.background.take();
        change(&mut inner, node, &style);
        let named = node.attribute("bgcolor").map(str::to_ascii_lowercase);
        let fill = inner.look.background.take();
        let fill = fill.or_else(|| css::color(&named?)).or(row);
        let span = |name: &str| {
            let value = node
                .attribute(name)
                .and_then(|value| value.trim().parse().ok());
            value.unwrap_or(1).clamp(1, MAX_SPAN)
        };
        let outer = std::mem::take(&mut self.blocks);
        self.children(id, &inner, depth + 1);
        self.finish();
        let blocks = std::mem::replace(&mut self.blocks, outer);
        let mut paragraphs: Vec<Paragraph> = blocks.into_iter().flat_map(flat).collect();
        if paragraphs.is_empty() {
            paragraphs.push(Paragraph::default());
        }
        Cell {
            paragraphs,
            columns: span("colspan"),
            rows: span("rowspan"),
            fill: fill.filter(|color| *color != [255; 3]),
            is_heading: node.tag() == "th",
        }
    }
}

/// Вложенная таблица остаётся строками с табуляцией.
fn flat(block: Block) -> Vec<Paragraph> {
    match block {
        Block::Paragraph(paragraph) => vec![paragraph],
        Block::Table(table) => {
            let rows = table.texts().into_iter().map(|row| {
                let mut paragraph = Paragraph::default();
                paragraph.push(&row.join("\t"), &Look::default());
                paragraph
            });
            rows.collect()
        }
    }
}
