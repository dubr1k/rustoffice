//! Вставка и удаление таблицы целиком.

use std::collections::HashSet;

use ro_i18n::Phrase;

use super::{MAX_COLUMNS, MAX_ROWS, MIN_WIDTH, outside};
use crate::{
    Document, EditError, LineSpacing, Operation, Paragraph, ParagraphFormat, ParagraphId, Place,
    Position, Selection, Table, TableLine, WriterTransaction,
};

/// Таблица вместе с абзацами ячеек.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TableContent {
    /// Номер таблицы среди остальных в порядке чтения.
    pub index: usize,
    /// Место первого абзаца в документе.
    pub at: usize,
    pub table: Table,
    pub paragraphs: Vec<Paragraph>,
}

fn table_of(paragraph: &Paragraph) -> Option<usize> {
    match paragraph.place {
        Place::Cell { table, .. } => Some(table as usize),
        Place::Body => None,
    }
}

impl Document {
    /// Можно ли вставить таблицу. В ячейке нужно место хотя бы для столбца.
    pub fn can_insert_table(&self, selection: &Selection) -> bool {
        self.paragraph(selection.head.paragraph)
            .is_ok_and(|near| match near.place {
                Place::Body => true,
                place => self.cell_width(place) >= Some(MIN_WIDTH),
            })
    }

    /// Таблица, в которой стоит выделение, если её можно удалить без потерь.
    pub fn removable_table(&self, selection: &Selection) -> Option<usize> {
        let table = |position: Position| table_of(self.paragraph(position.paragraph).ok()?);
        let number = table(selection.head)?;
        let is_free = self.tables.get(number)?.is_removable();
        (table(selection.anchor) == Some(number) && is_free).then_some(number)
    }

    /// Вставляет таблицу после абзаца с курсором, а пустой абзац оставляет
    /// под ней. В ячейке получается вложенная таблица. `values` заполняют ячейки с первой, перевод строки начинает
    /// в ячейке новый абзац.
    pub fn insert_table(
        &self,
        selection: &Selection,
        rows: u32,
        columns: u32,
        values: &[Vec<String>],
    ) -> Result<WriterTransaction, EditError> {
        let index = self.index_of(selection.head.paragraph)?;
        let near = &self.paragraphs()[index];
        let place = near.place;
        if !(1..=MAX_ROWS).contains(&rows) || !(1..=MAX_COLUMNS).contains(&columns) {
            return Err(EditError::Structure(Phrase::new(
                "в таблице может быть до 63 столбцов и 32767 строк",
                "a table can have up to 63 columns and 32767 rows",
            )));
        }
        let width = self.cell_width(place);
        let width = width.unwrap_or_else(|| self.text_width(near.id));
        if width / columns < MIN_WIDTH {
            return Err(EditError::Structure(Phrase::new(
                "Столько столбцов не помещается: каждому нужно хотя бы 10 пт",
                "That many columns do not fit: each needs at least 10 pt",
            )));
        }
        let paragraphs = self.paragraphs();
        let is_beside = |at: usize| paragraphs.get(at).is_some_and(|p| p.place == place);
        // Две таблицы подряд Word показывает одной, поэтому между ними, в
        // конце документа и в конце ячейки нужен абзац.
        let follows_table = index > 0 && !is_beside(index - 1) && self.follows_table(index, place);
        let above = near.is_empty() && near.section.is_none() && !follows_table;
        let at = if above { index } else { index + 1 };
        let number = paragraphs[..at]
            .iter()
            .chain([near])
            .filter_map(table_of)
            .max()
            .map_or(0, |last| last + 1);
        let mut table = Table {
            borders: crate::TableBorders::Visible,
            place,
            rows,
            columns,
            widths: vec![width / columns; columns as usize],
            row_lines: vec![TableLine::default(); rows as usize],
            column_lines: vec![TableLine::default(); columns as usize],
            ..Table::default()
        };
        table.widths[0] += width % columns;
        // Заголовок и список остаются в тексте, прочий стиль продолжается.
        let style = near
            .style
            .clone()
            .filter(|_| self.heading_level(near).is_none() && near.list.is_none());
        let blank = |id: u32, text: &str| Paragraph {
            style: style.clone(),
            ..Paragraph::new(ParagraphId(id), text)
        };
        let mut cells = Vec::new();
        for row in 0..rows {
            for column in 0..columns {
                let text = values
                    .get(row as usize)
                    .and_then(|line| line.get(column as usize))
                    .map_or("", String::as_str);
                for line in text.replace("\r\n", "\n").split('\n') {
                    cells.push(Paragraph {
                        place: Place::Cell {
                            table: number as u32,
                            row,
                            column,
                        },
                        // Плотные строки, как в новой таблице Word.
                        format: ParagraphFormat {
                            space_before: Some(0),
                            space_after: Some(0),
                            line: Some(LineSpacing::Multiple(240)),
                            ..ParagraphFormat::default()
                        },
                        ..blank(self.next_id + cells.len() as u32, line)
                    });
                }
            }
        }
        let caret = Position::new(cells[0].id, 0);
        let count = cells.len();
        let mut operations = vec![Operation::InsertTable(Box::new(TableContent {
            index: number,
            at,
            table,
            paragraphs: cells,
        }))];
        if !is_beside(at) {
            operations.push(Operation::Insert {
                index: at + count,
                paragraph: Box::new(Paragraph {
                    place,
                    ..blank(self.next_id + count as u32, "")
                }),
            });
        }
        let label = Phrase::new("Новая таблица", "Insert table");
        Ok(WriterTransaction::new(label, operations).select(Selection::caret(caret)))
    }

    pub fn remove_table(&self, number: usize) -> Result<WriterTransaction, EditError> {
        let mut work = self.clone();
        let removed = work.take_table(number)?;
        let next = match &removed {
            Operation::InsertTable(content) => content.at.min(work.paragraphs.len() - 1),
            _ => 0,
        };
        let caret = Position::new(work.paragraphs[next].id, 0);
        let label = Phrase::new("Удаление таблицы", "Delete table");
        Ok(
            WriterTransaction::single(label, Operation::RemoveTable(number))
                .select(Selection::caret(caret)),
        )
    }

    /// Перед абзацем уже стоит таблица из того же места.
    fn follows_table(&self, index: usize, place: Place) -> bool {
        let previous = &self.paragraphs()[index - 1];
        let mut number = table_of(previous);
        while let Some(table) = number.and_then(|number| self.tables.get(number)) {
            if table.place == place {
                return true;
            }
            number = match table.place {
                Place::Cell { table, .. } if Some(table as usize) < number => Some(table as usize),
                _ => None,
            };
        }
        false
    }

    fn renumber_tables(&mut self, change: impl Fn(u32) -> u32) {
        let paragraphs = self.paragraphs.iter_mut().map(|p| &mut p.place);
        let tables = self.tables.iter_mut().map(|table| &mut table.place);
        for place in paragraphs.chain(tables) {
            if let Place::Cell { table, .. } = place {
                *table = change(*table);
            }
        }
    }

    pub(crate) fn put_table(&mut self, content: &TableContent) -> Result<Operation, EditError> {
        let TableContent {
            index,
            at,
            table,
            paragraphs,
        } = content;
        let count = self.paragraphs.len();
        let known: HashSet<_> = self.paragraphs.iter().map(|p| p.id).collect();
        let is_split = match table.place {
            Place::Body => {
                *at > 0
                    && *at < count
                    && table_of(&self.paragraphs[*at]).is_some()
                    && table_of(&self.paragraphs[*at]) == table_of(&self.paragraphs[*at - 1])
            }
            // Рядом должен быть хотя бы один абзац той же ячейки.
            Place::Cell { table, .. } if table as usize >= *index => true,
            place => {
                let near = [at.checked_sub(1), Some(*at)].into_iter().flatten();
                let mut near = near.filter_map(|at| self.paragraphs.get(at));
                !near.any(|paragraph| paragraph.place == place)
            }
        };
        let is_own = paragraphs
            .iter()
            .all(|p| table_of(p) == Some(*index) && !known.contains(&p.id));
        if *at > count || *index > self.tables.len() || paragraphs.is_empty() || is_split || !is_own
        {
            return Err(outside());
        }
        let from = *index as u32;
        self.renumber_tables(|table| table + u32::from(table >= from));
        self.tables.insert(*index, table.clone());
        self.count_nested(table.place, |count| count + 1);
        paragraphs.iter().for_each(|own| self.meet(own.id));
        self.paragraphs.splice(*at..*at, paragraphs.iter().cloned());
        Ok(Operation::RemoveTable(*index))
    }

    pub(crate) fn take_table(&mut self, number: usize) -> Result<Operation, EditError> {
        let table = self.tables.get(number).ok_or_else(|| {
            EditError::Structure(Phrase::new(
                "в документе нет такой таблицы",
                "the document has no such table",
            ))
        })?;
        if !table.is_removable() {
            return Err(EditError::Structure(Phrase::new(
                "Таблица содержит вложенные таблицы, исправления структуры или скрытые части, удалить её нельзя",
                "The table has nested tables, tracked structure changes or hidden parts and cannot be deleted",
            )));
        }
        let is_inside = |p: &Paragraph| table_of(p) == Some(number);
        let at = self.paragraphs.iter().position(is_inside);
        let at = at.ok_or_else(outside)?;
        let inside = self.paragraphs[at..].iter().take_while(|p| is_inside(p));
        let mut count = 0;
        for paragraph in inside {
            crate::operation::check_content(paragraph)?;
            count += 1;
        }
        if count == self.paragraphs.len() {
            return Err(EditError::Structure(Phrase::new(
                "в документе должен остаться хотя бы один абзац",
                "the document must keep at least one paragraph",
            )));
        }
        let paragraphs = self.paragraphs.splice(at..at + count, []).collect();
        let table = self.tables.remove(number);
        self.count_nested(table.place, |count| count.saturating_sub(1));
        let from = number as u32;
        self.renumber_tables(|table| table - u32::from(table > from));
        Ok(Operation::InsertTable(Box::new(TableContent {
            index: number,
            at,
            table,
            paragraphs,
        })))
    }
}
