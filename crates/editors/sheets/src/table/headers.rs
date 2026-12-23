//! Заголовки таблицы. Название столбца хранится дважды: в ячейке и в описании
//! таблицы. Если они разойдутся, Excel сочтёт книгу повреждённой, поэтому любая
//! правка ячейки заголовка дополняется правкой таблицы.

use std::collections::{BTreeMap, HashSet};

use ro_calc::{CellKey, Range, SheetId, TableColumn, Value};
use ro_i18n::Phrase;

use crate::{Content, EditError, Operation, SheetTable, Workbook};

const FORMULA: Phrase = Phrase::new(
    "в заголовке таблицы Excel может стоять только текст, а не формула",
    "a table header can hold only text, not a formula",
);

/// Названия без пустых и повторов. `None` — столбец меняется, `Some` — его
/// название остаётся прежним.
fn unique(titles: Vec<(String, bool)>, base: &str) -> Vec<String> {
    let lower = |text: &str| text.to_lowercase();
    let kept = titles.iter().filter(|(_, is_kept)| *is_kept);
    let mut used: HashSet<String> = kept.map(|(title, _)| lower(title)).collect();
    let titles = titles.into_iter().map(|(title, is_kept)| {
        if is_kept || (!title.is_empty() && used.insert(lower(&title))) {
            return title;
        }
        let (stem, first) = match title.is_empty() {
            true => (base, 1u32),
            false => (title.as_str(), 2),
        };
        let mut names = (first..).map(|number| format!("{stem}{number}"));
        let free = names.find(|name| used.insert(lower(name)));
        free.unwrap_or_default()
    });
    titles.collect()
}

impl Workbook {
    fn column_base(&self) -> &'static str {
        self.book.environment.language.pick("Столбец", "Column")
    }

    /// Текст, каким значение видно в ячейке.
    fn title(&self, key: CellKey, value: &Value) -> String {
        match value {
            Value::Blank => String::new(),
            Value::Text(text) => text.to_string(),
            value => {
                let (language, is_1904) =
                    (self.book.environment.language, self.book.settings.date_1904);
                self.format(key)
                    .number
                    .render(value, language, is_1904)
                    .text
            }
        }
    }

    /// Названия столбцов по ячейкам строки `row` и правки, после которых в
    /// ячейках стоят они же. `known` — столбцы с уже готовыми названиями.
    pub(super) fn read_titles(
        &self,
        sheet: SheetId,
        row: Range,
        known: &[TableColumn],
        operations: &mut Vec<Operation>,
    ) -> Vec<TableColumn> {
        let keys: Vec<CellKey> = row.cells().map(|cell| CellKey::new(sheet, cell)).collect();
        let titles = keys
            .iter()
            .enumerate()
            .map(|(index, key)| match known.get(index) {
                Some(column) => (column.name.clone(), true),
                None => (self.title(*key, &self.book.value(*key)), false),
            });
        let titles = unique(titles.collect(), self.column_base());
        for (key, title) in keys.iter().zip(&titles) {
            let is_same = matches!(self.book.value(*key), Value::Text(text) if *text == **title);
            if !is_same || self.book.formula(*key).is_some() {
                let content = Content::Value(Value::Text(title.as_str().into()));
                operations.push(Operation::SetCell { key: *key, content });
            }
        }
        titles
            .into_iter()
            .map(|name| TableColumn { name })
            .collect()
    }

    /// Дополняет правку ячеек правкой таблиц, заголовки которых она меняет.
    pub(crate) fn follow_headers(
        &self,
        mut operations: Vec<Operation>,
    ) -> Result<Vec<Operation>, EditError> {
        let is_shift = |operation: &Operation| {
            matches!(
                operation,
                Operation::SetTable { .. }
                    | Operation::Restructure { .. }
                    | Operation::SortRows { .. }
                    | Operation::RestoreCells { .. }
                    | Operation::AttachSheet(_)
                    | Operation::DetachSheet { .. }
            )
        };
        // Команды, которые сдвигают ячейки или меняют таблицу, готовят
        // заголовки сами.
        if self.book.tables().is_empty() || operations.iter().any(is_shift) {
            return Ok(operations);
        }
        let mut last: BTreeMap<CellKey, usize> = BTreeMap::new();
        for (index, operation) in operations.iter().enumerate() {
            if let Operation::SetCell { key, .. } = operation {
                last.insert(*key, index);
            }
        }
        let mut added = Vec::new();
        for table in self.book.tables().iter().filter(|table| table.has_header) {
            let mut row = table.range;
            row.end.row = row.start.row;
            let keys = || row.cells().map(|cell| CellKey::new(table.sheet, cell));
            if !keys().any(|key| last.contains_key(&key)) {
                continue;
            }
            let mut titles = Vec::new();
            for (column, key) in table.columns.iter().zip(keys()) {
                let title = match last.get(&key).map(|index| &operations[*index]) {
                    Some(Operation::SetCell { content, .. }) => match content {
                        Content::Value(value) => (self.title(key, value), false),
                        Content::Stored(_) => (column.name.clone(), true),
                        Content::Formula(_) => return Err(EditError::Rule(FORMULA)),
                    },
                    _ => (column.name.clone(), true),
                };
                titles.push(title);
            }
            let titles = unique(titles, self.column_base());
            for (key, title) in keys().zip(&titles) {
                if let Some(Operation::SetCell { content, .. }) =
                    last.get(&key).and_then(|index| operations.get_mut(*index))
                    && matches!(content, Content::Value(_))
                {
                    *content = Content::Value(Value::Text(title.as_str().into()));
                }
            }
            let columns: Vec<TableColumn> = titles
                .into_iter()
                .map(|name| TableColumn { name })
                .collect();
            if columns == table.columns {
                continue;
            }
            let SheetTable { table, look } = self.with_look(table);
            if look.is_linked {
                return Err(EditError::Rule(super::commands::LINKED));
            }
            added.push(Operation::SetTable {
                name: Some(table.name.clone()),
                table: Some(Box::new(SheetTable {
                    table: ro_calc::Table { columns, ..table },
                    look,
                })),
                undo: None,
            });
        }
        operations.extend(added);
        Ok(operations)
    }
}

#[cfg(test)]
mod tests {
    use super::unique;

    #[test]
    fn titles_are_filled_and_numbered() {
        let titles = [
            ("Цена", true),
            ("", false),
            ("цена", false),
            ("Итог", false),
        ];
        let titles = titles.map(|(title, is_kept)| (title.to_owned(), is_kept));
        assert_eq!(
            unique(titles.to_vec(), "Столбец"),
            ["Цена", "Столбец1", "цена2", "Итог"]
        );
    }
}
