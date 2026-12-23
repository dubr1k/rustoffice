//! Какие события дают правки книги.

use std::collections::{BTreeMap, BTreeSet};

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_sheets::{Operation, StructureChange, Workbook};

use crate::Occasion;

/// Затронутые ячейки одного листа.
#[derive(Default)]
struct Touched {
    cells: BTreeSet<Cell>,
    areas: Vec<Range>,
}

impl Touched {
    fn ranges(self) -> Vec<Range> {
        let mut output = self.areas;
        output.extend(areas(&self.cells));
        output
    }
}

/// Строки или столбцы, которые вставили или удалили.
fn lines(edit: StructureEdit) -> Range {
    let last = |at: u32, count: u32| at + count.saturating_sub(1);
    match edit {
        StructureEdit::InsertRows { at, count } | StructureEdit::DeleteRows { at, count } => {
            let end = Cell::new(last(at, count).min(MAX_ROWS - 1), MAX_COLUMNS - 1);
            Range::new(Cell::new(at, 0), end)
        }
        StructureEdit::InsertColumns { at, count } | StructureEdit::DeleteColumns { at, count } => {
            let end = Cell::new(MAX_ROWS - 1, last(at, count).min(MAX_COLUMNS - 1));
            Range::new(Cell::new(0, at), end)
        }
    }
}

/// События по операциям, которые книга уже приняла. `age` — сколько правок
/// структуры было до них.
pub(crate) fn occasions<'a>(
    operations: impl Iterator<Item = &'a Operation>,
    book: &Workbook,
    age: usize,
) -> Vec<Occasion> {
    let mut touched: BTreeMap<SheetId, Touched> = BTreeMap::new();
    let mut is_changed = false;
    for operation in operations {
        is_changed = true;
        match operation {
            Operation::SetCell { key, .. } => {
                touched.entry(key.sheet).or_default().cells.insert(key.cell);
            }
            Operation::SortRows { sheet, range, .. } => {
                touched.entry(*sheet).or_default().areas.push(*range);
            }
            Operation::Restructure { sheet, edit, .. } => {
                let own = touched.entry(*sheet).or_default();
                // Прежние места сдвинулись вместе со строками.
                let known = std::mem::take(own).ranges().into_iter();
                own.areas = known.filter_map(|range| edit.range(range)).collect();
                own.areas.push(lines(*edit));
            }
            _ => {}
        }
    }
    if !is_changed {
        return Vec::new();
    }
    let changes = book.structure().get(age..).unwrap_or_default().iter();
    let added = changes.filter_map(|own| match own {
        StructureChange::Add { sheet, .. } | StructureChange::Copy { sheet, .. } => Some(*sheet),
        _ => None,
    });
    let mut output: Vec<Occasion> = added.map(Occasion::Added).collect();
    let touched = touched.into_iter();
    let touched = touched.map(|(sheet, own)| (sheet, own.ranges()));
    let touched = touched.filter(|(_, own)| !own.is_empty());
    output.extend(touched.map(|(sheet, own)| Occasion::Changed(sheet, own)));
    let evaluated = book.last_calculation.evaluated.iter();
    let sheets: BTreeSet<SheetId> = evaluated.map(|key| key.sheet).collect();
    output.extend(sheets.into_iter().map(Occasion::Calculated));
    output
}

/// Прямоугольники, которые вместе покрывают ячейки без наложений.
pub(crate) fn areas(cells: &BTreeSet<Cell>) -> Vec<Range> {
    let mut places: Vec<(u32, u32)> = cells.iter().map(|own| (own.row, own.column)).collect();
    places.sort_unstable();
    let mut output: Vec<Range> = Vec::new();
    // Области, которые закончились строкой выше.
    let mut open: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < places.len() {
        let row = places[at].0;
        let mut next: Vec<usize> = Vec::new();
        while at < places.len() && places[at].0 == row {
            let first = places[at].1;
            let mut last = first;
            at += 1;
            while places.get(at) == Some(&(row, last + 1)) {
                last += 1;
                at += 1;
            }
            let same = |own: &usize| {
                let own = &output[*own];
                (own.start.column, own.end.column, own.end.row + 1) == (first, last, row)
            };
            match open.iter().copied().find(same) {
                Some(known) => {
                    output[known].end.row = row;
                    next.push(known);
                }
                None => {
                    next.push(output.len());
                    output.push(Range::new(Cell::new(row, first), Cell::new(row, last)));
                }
            }
        }
        open = next;
    }
    output
}
