//! Таблица Numbers на листе Excel.

use std::sync::Arc;

use ro_calc::{Cell, Formula, FormulaKind, Range};
use ro_i18n::Language;
use ro_ledger::{Align, Columns, Edge, Edges, Entry, Ledger, Look, Row, Sheet, VerticalAlign};
use ro_shapes::Dash;
use ro_sheets::{BorderLine, Hyperlink, LinkTarget, SheetComment};

use super::words;
use crate::draw::Anchor;
use crate::file::File;
use crate::lost::Loss;
use crate::paint::Keeper;
use crate::remarks;
use crate::table::{self, Content, Grid, Stroke, Table};
use crate::text::{self, Texts};

/// До этого размера оформлены и пустые ячейки: у них есть линии и заливка.
const MAX_FILLED: u64 = 200_000;

fn edge(own: Stroke) -> Edge {
    let is_wide = own.width >= 1.4;
    Edge {
        line: match own.dash {
            Dash::Solid if own.width < 0.4 => BorderLine::Hair,
            Dash::Solid if own.width < 1.4 => BorderLine::Thin,
            Dash::Solid if own.width < 2.6 => BorderLine::Medium,
            Dash::Solid => BorderLine::Thick,
            Dash::Dot | Dash::SystemDot => BorderLine::Dotted,
            Dash::DashDot | Dash::LongDashDot if is_wide => BorderLine::MediumDashDot,
            Dash::DashDot | Dash::LongDashDot => BorderLine::DashDot,
            _ if is_wide => BorderLine::MediumDashed,
            _ => BorderLine::Dashed,
        },
        color: Some(own.color).filter(|own| *own != [0; 3]),
    }
}

fn look(own: &table::Look, strokes: [Option<Stroke>; 4], number: Option<String>) -> Look {
    // Линии таблицы идут по кругу, а у Excel сначала бока.
    let [left, top, right, bottom] = strokes.map(|own| own.map(edge));
    Look {
        number: number.unwrap_or_else(|| "General".to_owned()),
        font: words::font(&own.letters),
        fill: own.fill.map(|ink| ink.flat()),
        edges: Edges {
            sides: [left, right, top, bottom],
            ..Edges::default()
        },
        horizontal: match own.align {
            Some(text::Align::Left) => Align::Left,
            Some(text::Align::Center) => Align::Center,
            Some(text::Align::Right) => Align::Right,
            Some(text::Align::Justify) => Align::Justify,
            _ => Align::General,
        },
        vertical: match own.anchor {
            Anchor::Top => VerticalAlign::Top,
            Anchor::Middle => VerticalAlign::Center,
            Anchor::Bottom => VerticalAlign::Bottom,
        },
        wrap: own.wraps,
        ..Look::default()
    }
}

fn formula(text: &str, cell: Cell) -> Option<Arc<Formula>> {
    let kind = FormulaKind::Dynamic;
    Formula::parse(text, Language::English, kind, cell)
        .ok()
        .map(Arc::new)
}

/// Заполняет лист ячейками таблицы. `own` — её номер среди всех таблиц.
pub fn fill<'a>(
    ledger: &mut Ledger,
    (file, texts): (&'a File, &mut Texts<'a>),
    table: &mut Table<'a>,
    (grids, own): (&[Grid], usize),
    keeper: &mut dyn Keeper,
) -> Sheet {
    let mut sheet = Sheet {
        name: grids[own].sheet.clone(),
        default_width: Some(table.column_width),
        default_height: Some(table.row_height),
        // Линии у таблицы свои, сетки листа за ней нет.
        hides_grid: true,
        frozen: Cell::new(
            if table.is_frozen.0 {
                table.header_rows
            } else {
                0
            },
            if table.is_frozen.1 {
                table.header_columns
            } else {
                0
            },
        ),
        ..Sheet::default()
    };
    for (column, band) in &table.column_bands {
        if *column < table.columns {
            sheet.columns.push(Columns {
                first: *column,
                last: *column,
                width: Some(band.size),
                is_hidden: band.is_hidden,
                ..Columns::default()
            });
        }
    }
    for (row, band) in table.row_bands.range(..table.rows) {
        let own = Row {
            height: Some(band.size),
            is_hidden: band.is_hidden,
            ..Row::default()
        };
        sheet.rows.insert(*row, own);
    }
    let area = |own: &table::Area| {
        Range::new(
            Cell::new(own.rows.0, own.columns.0),
            Cell::new(own.rows.1, own.columns.1),
        )
    };
    sheet.merged = table.merged.iter().map(area).collect();
    let total = u64::from(table.rows) * u64::from(table.columns);
    let places: Vec<(u32, u32)> = match total <= MAX_FILLED {
        true => (0..table.rows)
            .flat_map(|row| (0..table.columns).map(move |column| (row, column)))
            .collect(),
        false => table.cells.keys().copied().collect(),
    };
    let mut next = 1;
    for at in places {
        let entry = table.cells.get(&at).copied().unwrap_or_default();
        let cell = Cell::new(at.0, at.1);
        let own_look = table.look(texts, file, at);
        let number = table.format(&entry);
        let look = ledger.look(look(&own_look, table.strokes(at.0, at.1), number));
        let mut output = Entry {
            value: table.value(texts, file, &entry),
            look,
            ..Entry::default()
        };
        if entry.formula.is_some() {
            let own = table.formula(at, &entry, grids, own);
            output.formula = own.and_then(|own| formula(&own, cell));
            if output.formula.is_none() {
                keeper.lose(Loss::Formula);
            }
        }
        if let Content::Rich(_) = entry.content {
            let lines = texts.read(table.storage(file, &entry));
            let (runs, link) = words::runs(&lines, &own_look.letters);
            // У формулы результат — простой текст.
            if output.formula.is_none() {
                output.runs = runs;
            }
            sheet.extras.links.extend(link.map(|link| Hyperlink {
                range: Range::cell(cell),
                target: LinkTarget::external(link),
                tip: String::new(),
            }));
        }
        let thread = table.comment(&entry);
        let thread = thread.and_then(|id| remarks::thread(file, id, &mut next));
        sheet
            .extras
            .comments
            .extend(thread.map(|thread| SheetComment {
                cell,
                thread,
                is_note: false,
            }));
        if entry.has_control {
            keeper.lose(Loss::Format);
        }
        sheet.cells.insert(cell, output);
    }
    sheet
}
