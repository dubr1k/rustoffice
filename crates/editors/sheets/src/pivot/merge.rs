//! Объединённые подписи групп. Правила взяты из книг, которые сохранил Excel.

use std::collections::HashSet;

use ro_calc::{Cell, Range};

use super::{LineKind, PivotForm, PivotLine, PivotTable};

impl PivotTable {
    /// Области, в которые сводятся подписи групп и итогов.
    pub(super) fn merges(&self) -> Vec<Range> {
        let mut output = Vec::new();
        if !self.merges_labels {
            return output;
        }
        let start = self.range.start;
        let mut add = |from: (usize, usize), to: (usize, usize)| {
            let cell = |(row, column): (usize, usize)| {
                Cell::new(start.row + row as u32, start.column + column as u32)
            };
            if from != to {
                output.push(Range {
                    start: cell(from),
                    end: cell(to),
                });
            }
        };
        let (header, labels) = (self.header_rows as usize, self.label_columns as usize);
        if self.form == PivotForm::Tabular && !self.rows.is_empty() {
            for (at, line) in self.row_lines.iter().enumerate() {
                let (row, last) = (header + at, labels - 1);
                match line.kind {
                    // Подпись итога занимает все столбцы подписей справа.
                    LineKind::Grand => add((row, 0), (row, last)),
                    LineKind::Subtotal => add((row, line.path.len() - 1), (row, last)),
                    LineKind::Item => {
                        for (level, count) in spans(&self.row_lines, at) {
                            add((row, level), (row + count - 1, level));
                        }
                    }
                }
            }
        }
        if self.columns.is_empty() {
            return output;
        }
        for (at, line) in self.column_lines.iter().enumerate() {
            let (column, last) = (labels + at, header - 1);
            match line.kind {
                LineKind::Grand => add((1, column), (last, column)),
                LineKind::Subtotal => add((line.path.len(), column), (last, column)),
                LineKind::Item => {
                    for (level, count) in spans(&self.column_lines, at) {
                        add((level + 1, column), (level + 1, column + count - 1));
                    }
                }
            }
        }
        output
    }

    /// Ячейки с подписями объединённых областей.
    pub(super) fn merged_cells(&self) -> HashSet<Cell> {
        self.merges().iter().map(|own| own.start).collect()
    }
}

/// Уровни, подпись которых начинается на этой строке, и сколько строк подряд
/// занимает группа. Итог самой группы в неё не входит.
fn spans(lines: &[PivotLine], at: usize) -> impl Iterator<Item = (usize, usize)> {
    let path = &lines[at].path;
    let holds = |line: &PivotLine, level: usize| {
        let is_own_total = line.kind == LineKind::Subtotal && line.path.len() == level + 1;
        line.path.starts_with(&path[..=level]) && !is_own_total
    };
    (0..path.len()).filter_map(move |level| {
        let is_first = at == 0 || !holds(&lines[at - 1], level);
        let rest = lines[at..].iter().take_while(|own| holds(own, level));
        is_first.then(|| (level, rest.count()))
    })
}
