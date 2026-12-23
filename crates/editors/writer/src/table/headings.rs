//! Строки заголовка, которые повторяются на каждой странице таблицы.

use ro_i18n::Phrase;

use super::outside;
use crate::{Document, EditError, Operation, Selection, Table, WriterTransaction};

impl Table {
    /// Сколько первых строк подряд повторяются на следующих страницах.
    pub fn heading_rows(&self) -> u32 {
        let lines = self.row_lines.iter();
        lines.take_while(|line| line.is_heading).count() as u32
    }
}

impl Document {
    /// Таблица и последняя выделенная строка.
    pub fn heading_spot(&self, selection: &Selection) -> Option<(usize, u32)> {
        let (number, from, to) = self.selected_cells(selection)?;
        let table = self.tables.get(number)?;
        let end = |(row, column)| {
            let area = table.area_at(row, column);
            area.row + area.rows.max(1)
        };
        let count = end(from).max(end(to));
        (count as usize <= table.row_lines.len()).then_some((number, count))
    }

    /// Повторяет на каждой странице первые `count` строк, ноль снимает повтор.
    pub fn set_heading_rows(
        &self,
        number: usize,
        count: u32,
    ) -> Result<WriterTransaction, EditError> {
        let table = self.tables.get(number).ok_or_else(outside)?;
        let count = count as usize;
        if count > table.row_lines.len() {
            return Err(outside());
        }
        let label = Phrase::new("Повтор строк заголовка", "Repeat header rows");
        let flags: Vec<bool> = (0..table.row_lines.len()).map(|row| row < count).collect();
        let is_same = table.heading_rows() as usize == count
            && table.row_lines[count..].iter().all(|line| !line.is_heading);
        Ok(match is_same {
            true => WriterTransaction::new(label, Vec::new()),
            false => WriterTransaction::single(label, Operation::HeadingRows(number, flags)),
        })
    }

    pub(crate) fn swap_headings(
        &mut self,
        number: usize,
        flags: &[bool],
    ) -> Result<Operation, EditError> {
        let table = self.tables.get_mut(number).ok_or_else(outside)?;
        if table.row_lines.len() != flags.len() {
            return Err(outside());
        }
        let lines = table.row_lines.iter_mut().zip(flags);
        let old = lines.map(|(line, flag)| std::mem::replace(&mut line.is_heading, *flag));
        let old = old.collect();
        Ok(Operation::HeadingRows(number, old))
    }
}
