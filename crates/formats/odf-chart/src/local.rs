//! Таблица с данными внутри диаграммы.

use ro_codecs::xml::NodeId;
use ro_odf::Part;

use crate::LOCAL;

/// Предел ячеек: повторы в маленьком файле описывают миллионы.
const MAX_CELLS: usize = 200_000;

/// Имя встроенной таблицы должно совпасть целиком. В имени листа книги
/// тоже может встретиться «local-table».
pub(crate) fn address(text: &str) -> Option<&str> {
    text.trim()
        .trim_start_matches('$')
        .strip_prefix(LOCAL)?
        .strip_prefix('.')
}

#[derive(Default)]
pub(crate) struct Local {
    rows: Vec<Vec<(String, Option<f64>)>>,
}

impl Local {
    pub fn read(part: &Part, chart: NodeId) -> Self {
        let mut local = Self::default();
        if let Some(table) = part.child(chart, "table:table") {
            let mut left = MAX_CELLS;
            local.gather(part, table, &mut left, 0);
        }
        local
    }

    fn gather(&mut self, part: &Part, node: NodeId, left: &mut usize, depth: usize) {
        for child in part.elements(node) {
            match part.name(child) {
                ("table", "table-row") => {
                    let count = part.number(child, "table:number-rows-repeated");
                    let row = cells(part, child, left);
                    for _ in 0..count.unwrap_or(1).clamp(1, 10_000) {
                        let Some(rest) = left.checked_sub(row.len().max(1)) else {
                            return;
                        };
                        *left = rest;
                        self.rows.push(row.clone());
                    }
                }
                ("table", "table-rows" | "table-header-rows") if depth < 4 => {
                    self.gather(part, child, left, depth + 1);
                }
                _ => {}
            }
        }
    }

    /// Ячейки по адресу вида `local-table.$B$2:.$B$4`. `None` — адрес ведёт не
    /// сюда.
    pub fn at(&self, text: &str) -> Option<Vec<&(String, Option<f64>)>> {
        let rest = address(text)?;
        let (from, to) = rest.split_once(':').unwrap_or((rest, rest));
        let cell = |text: &str| {
            let text = text.rsplit('.').next()?.replace('$', "");
            let split = text.find(|symbol: char| symbol.is_ascii_digit())?;
            let (column, row) = text.split_at(split);
            let column = column.bytes().try_fold(0_usize, |sum, byte| {
                let digit = byte
                    .is_ascii_alphabetic()
                    .then(|| byte.to_ascii_uppercase() - b'A')?;
                Some(sum * 26 + usize::from(digit) + 1).filter(|sum| *sum <= 20_000)
            })?;
            let row: usize = row.parse().ok()?;
            Some((row.checked_sub(1)?, column.checked_sub(1)?))
        };
        let (from, to) = (cell(from)?, cell(to)?);
        let rows = self.rows.iter().take(to.0 + 1).skip(from.0);
        let cells = rows.flat_map(|row| row.iter().take(to.1 + 1).skip(from.1));
        Some(cells.collect())
    }
}

fn cells(part: &Part, row: NodeId, left: &mut usize) -> Vec<(String, Option<f64>)> {
    let mut output = Vec::new();
    for node in part.children(row, "table:table-cell") {
        let number = part.attribute(node, "office:value");
        let number = number.and_then(|own| own.trim().parse::<f64>().ok());
        let paragraphs = part.children(node, "text:p").map(|node| part.text(node));
        let text = paragraphs.collect::<Vec<_>>().join(" ");
        let count = part.number(node, "table:number-columns-repeated");
        let count = count.unwrap_or(1).clamp(1, 1000) as usize;
        for _ in 0..count.min(*left) {
            output.push((text.clone(), number.filter(|own| own.is_finite())));
        }
        *left -= count.min(*left);
    }
    output
}
