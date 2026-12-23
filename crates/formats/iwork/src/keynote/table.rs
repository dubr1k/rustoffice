//! Таблица слайда.

use ro_calc::Value;
use ro_slides::shapes::{Color, Fill, Line};
use ro_slides::{Align, Anchor, Cell, Row, Table, TextParagraph, TextRun};

use super::words;
use crate::draw;
use crate::file::File;
use crate::paint::{Keeper, emu};
use crate::table::{self, Content, Look, Stroke};
use crate::text::Texts;

/// Больше строк и столбцов на слайде не показать.
pub const MAX_ROWS: u32 = 1000;
pub const MAX_COLUMNS: u32 = 256;

fn line(own: Option<Stroke>) -> Line {
    own.map_or_else(Line::default, |own| Line {
        dash: own.dash,
        ..Line::solid(Color::rgb(own.color), emu(own.width).max(1))
    })
}

pub fn read<'a>(
    file: &'a File,
    texts: &mut Texts<'a>,
    keeper: &mut dyn Keeper,
    id: u64,
    number: u32,
) -> Option<Table> {
    let mut own = table::Table::read(file, id, keeper)?;
    let (lines, shown) = own.shown_bands(MAX_ROWS, MAX_COLUMNS);
    let mut output = Table {
        widths: shown.iter().map(|at| emu(own.width(*at)).max(1)).collect(),
        ..Table::default()
    };
    for row in &lines {
        let cells = shown.iter().map(|column| {
            let area = own.area(*row, *column);
            // Скрытые строки и столбцы в объединение не входят.
            let across = shown.iter().filter(|own| area.has(area.rows.0, **own));
            let down = lines.iter().filter(|own| area.has(**own, area.columns.0));
            let first = (down.clone().next(), across.clone().next());
            let is_first = first == (Some(row), Some(column));
            if !is_first {
                return Cell {
                    is_covered: true,
                    ..Cell::new("")
                };
            }
            let look = own.look(texts, file, (*row, *column));
            // Значение объединения лежит в его первой ячейке.
            let at = (area.rows.0, area.columns.0);
            Cell {
                source: None,
                text: text(&own, file, texts, keeper, (at, &look, number)),
                span: (across.count() as u32, down.count() as u32),
                is_covered: false,
                fill: Some(match look.fill {
                    Some(ink) => Fill::Solid(ink.color(1.0)),
                    None => Fill::None,
                }),
                borders: own.strokes(*row, *column).map(|own| Some(line(own))),
                anchor: match look.anchor {
                    draw::Anchor::Top => Anchor::Top,
                    draw::Anchor::Middle => Anchor::Middle,
                    draw::Anchor::Bottom => Anchor::Bottom,
                },
                insets: look.insets.map(emu),
            }
        });
        let cells = cells.collect();
        output.rows.push(Row {
            source: None,
            height: emu(own.height(*row)).max(1),
            cells,
        });
    }
    (!output.rows.is_empty() && !output.widths.is_empty()).then_some(output)
}

fn text<'a>(
    table: &table::Table<'a>,
    file: &'a File,
    texts: &mut Texts<'a>,
    keeper: &mut dyn Keeper,
    (at, look, number): ((u32, u32), &Look, u32),
) -> Vec<TextParagraph> {
    let entry = table.cells.get(&at).copied().unwrap_or_default();
    if let Content::Rich(_) = entry.content {
        let lines = texts.read(table.storage(file, &entry));
        return words::paragraphs(file, &lines, &look.letters, number, keeper);
    }
    let value = table.value(texts, file, &entry);
    // Без указания числа стоят справа, логические значения посередине.
    let align = match (look.align, &value) {
        (None | Some(crate::text::Align::Natural), Value::Number(_)) => Align::End,
        (None | Some(crate::text::Align::Natural), Value::Bool(_)) => Align::Center,
        (own, _) => words::align(own),
    };
    let shown = table.shown(texts, file, &entry);
    let lines = shown.split('\n').map(|text| TextParagraph {
        runs: vec![TextRun {
            text: text.to_owned(),
            style: words::style(&look.letters),
            ..TextRun::default()
        }],
        align: Some(align),
        ..TextParagraph::default()
    });
    lines.collect()
}
