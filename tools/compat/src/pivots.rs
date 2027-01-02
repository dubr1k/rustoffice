//! Сверка сводных таблиц с готовыми числами, которые сохранил Excel.
//!
//! Каждая сводная обновляется отдельно, даже если в программе она закрыта для
//! правки: так видно, какие замки уже можно снять. Сравниваются только числа:
//! подписи зависят от языка программы.

use std::path::Path;

use ro_calc::{SheetId, Value};
use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize as _};
use ro_session::Model as _;
use ro_sheets::{Content, EditError, Operation, PivotEdit, PivotTable, Workbook};

use crate::saved::{books, program, same, shown};

#[derive(Debug, Default)]
pub struct Totals {
    pub books: usize,
    /// Сводные, где сошлись все числа, и где нет.
    pub same: usize,
    pub different: usize,
    /// Сводные, которые построить не удалось.
    pub failed: usize,
    /// Сошедшиеся сводные, которые программа держит закрытыми.
    pub locked: usize,
    pub numbers: usize,
}

/// Копия книги, где у каждой сводной свои данные и нет замков.
fn opened(book: &Workbook) -> Result<Workbook, EditError> {
    let mut output = book.clone();
    let mut sheets: Vec<SheetId> = book.pivots().map(|(sheet, _)| sheet).collect();
    sheets.dedup();
    let mut cache = 1_000;
    for sheet in sheets {
        let known = output.layout(sheet).map(|own| own.pivots.clone());
        let mut pivots = known.unwrap_or_default();
        for own in &mut pivots {
            own.lock = None;
            own.cache = cache;
            cache += 1;
        }
        output.apply(&Operation::SetPivots { sheet, pivots })?;
    }
    Ok(output)
}

/// Ячейки, где после обновления стоит другое число.
fn differences(book: &Workbook, edit: &[Operation]) -> Vec<String> {
    let changed = edit.iter().filter_map(|own| match own {
        Operation::SetCell {
            key,
            content: Content::Value(value),
        } => Some((*key, book.book.value(*key), value)),
        _ => None,
    });
    let is_number = |own: &Value| matches!(own, Value::Number(_) | Value::Error(_));
    changed
        .filter(|(_, before, after)| {
            (is_number(before) || is_number(after)) && !same(before, after)
        })
        .map(|(key, before, after)| {
            format!(
                "{}: {} → {}",
                book.address(key),
                shown(&before),
                shown(after)
            )
        })
        .collect()
}

fn numbers(book: &Workbook, sheet: SheetId, own: &PivotTable) -> usize {
    let cells = own
        .range
        .cells()
        .map(|cell| ro_calc::CellKey::new(sheet, cell));
    cells
        .filter(|key| matches!(book.book.value(*key), Value::Number(_)))
        .count()
}

/// Сверяет сводные всех книг папки, которые сохранил Excel.
pub fn check(folder: &Path) -> (Totals, String) {
    let mut totals = Totals::default();
    let mut table = String::from("Книга\tЛист\tСводная\tЗамок\tЧисел\tОтличий\tПримеры\n");
    let mut paths = Vec::new();
    books(folder, &mut paths);
    for path in paths {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let own = program(&bytes);
        let opening = OpenDocument::open(bytes, &OpenOptions::default());
        let Ok(OpenDocument::Sheets(document)) = opening else {
            continue;
        };
        let book = document.session.model();
        let program = own.unwrap_or_else(|| crate::saved::application(book));
        if !program.contains("Excel") || book.pivots().next().is_none() {
            continue;
        }
        let Ok(draft) = opened(book) else {
            continue;
        };
        totals.books += 1;
        let name = path.strip_prefix(folder).unwrap_or(&path).display();
        for (sheet, own) in book.pivots() {
            let lock = own.lock.map_or("", |own| own.get(Language::Russian));
            let title = book.book.sheet(sheet).map_or("", |own| own.name.as_str());
            let count = numbers(book, sheet, own);
            // Библиотеки пишут описание сводной без готовых чисел: сверять не с чем.
            if count == 0 {
                continue;
            }
            let (differs, examples) = match draft.edit_pivot(own.id, &[PivotEdit::Refresh]) {
                Ok(edit) => {
                    let all = differences(book, &edit.operations);
                    let first = all.iter().take(6).cloned().collect::<Vec<_>>();
                    (all.len().to_string(), first.join("; "))
                }
                Err(error) => ("—".to_owned(), error.localize(Language::Russian)),
            };
            match differs.as_str() {
                "0" => {
                    totals.same += 1;
                    totals.numbers += count;
                    totals.locked += usize::from(!lock.is_empty());
                }
                "—" => totals.failed += 1,
                _ => totals.different += 1,
            }
            table.push_str(&format!(
                "{name}\t{title}\t{}\t{lock}\t{count}\t{differs}\t{}\n",
                own.name,
                examples.replace(['\t', '\n'], " ")
            ));
        }
    }
    (totals, table)
}
