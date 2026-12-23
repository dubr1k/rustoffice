//! Таблицы: создание, строки и столбцы.

use ro_i18n::Phrase;

use super::merges::{area_at, areas, by_columns, by_rows, cover, grow, shrink};
use crate::{
    Cell, EditError, Frame, Link, Own, Presentation, Row, Shape, ShapeId, ShapeKind, SlideId,
    SlidesTransaction, Table, TableParts, TextParagraph,
};

/// Высота новой строки: 0,4 дюйма, как в PowerPoint.
const ROW: i64 = 370_840;
/// Больше таблица слайда не вмещает.
pub(crate) const LIMIT: usize = 75;

impl Shape {
    /// Пустая таблица со строкой заголовков и полосами.
    pub fn new_table(name: &str, rows: usize, columns: usize, frame: Frame, style: &str) -> Self {
        let (rows, columns) = (rows.clamp(1, LIMIT), columns.clamp(1, LIMIT));
        let width = frame.width / columns as i64;
        let table = Table {
            widths: vec![width; columns],
            rows: vec![
                Row {
                    source: None,
                    height: ROW,
                    cells: vec![Cell::new(""); columns],
                };
                rows
            ],
            style: style.to_owned(),
            parts: TableParts {
                first_row: true,
                banded_rows: true,
                ..TableParts::default()
            },
        };
        Self {
            name: name.to_owned(),
            kind: ShapeKind::Table,
            frame: Frame {
                width: width * columns as i64,
                height: ROW * rows as i64,
                ..frame
            },
            own: Own {
                frame: true,
                ..Own::default()
            },
            table: Some(table),
            ..Self::default()
        }
    }
}

impl Presentation {
    fn change_table(
        &self,
        slide: SlideId,
        shape: ShapeId,
        label: Phrase,
        change: impl FnOnce(&mut Table) -> Result<(), EditError>,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.shape(slide, shape)?;
        let table = known.table.as_ref();
        let mut table = table
            .ok_or_else(|| EditError::NoTable(known.name.clone()))?
            .clone();
        change(&mut table)?;
        self.change_shape(slide, shape, label, |shape| {
            shape.frame.width = table.widths.iter().sum();
            shape.frame.height = table.rows.iter().map(|row| row.height).sum();
            shape.table = Some(table);
        })
    }

    /// Вставляет пустую строку перед `at`. Оформление берётся у соседней,
    /// объединение, внутри которого она оказалась, растягивается.
    pub fn insert_row(
        &self,
        slide: SlideId,
        shape: ShapeId,
        at: usize,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Новая строка таблицы", "Insert table row");
        let mut chosen = (0, 0);
        let edit = self.change_table(slide, shape, label, |table| {
            if at > table.rows.len() || table.rows.len() >= LIMIT {
                return Err(EditError::UnknownPlace(at));
            }
            let near = table.rows.get(at.saturating_sub(1));
            let mut row = Row {
                source: None,
                ..near.ok_or(EditError::UnknownPlace(at))?.clone()
            };
            row.cells.iter_mut().for_each(clear);
            let mut areas = areas(table);
            table.rows.insert(at, row);
            grow(&mut areas, at, by_rows);
            cover(table, &areas);
            let own = area_at(&areas, (at, 0));
            chosen = (own.row, own.column);
            Ok(())
        })?;
        Ok(at_cell(edit, chosen))
    }

    pub fn remove_row(
        &self,
        slide: SlideId,
        shape: ShapeId,
        at: usize,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Удаление строки таблицы", "Delete table row");
        let mut chosen = (0, 0);
        let edit = self.change_table(slide, shape, label, |table| {
            if at >= table.rows.len() || table.rows.len() == 1 {
                return Err(EditError::UnknownPlace(at));
            }
            let mut areas = areas(table);
            // Начало объединения переходит в следующую строку вместе с текстом.
            for area in areas.iter().filter(|area| area.row == at && area.rows > 1) {
                let first = table.rows[at].cells[area.column].clone();
                table.rows[at + 1].cells[area.column] = first;
            }
            table.rows.remove(at);
            shrink(&mut areas, at, by_rows);
            cover(table, &areas);
            let own = area_at(&areas, (at.min(table.rows.len() - 1), 0));
            chosen = (own.row, own.column);
            Ok(())
        })?;
        Ok(at_cell(edit, chosen))
    }

    pub fn insert_column(
        &self,
        slide: SlideId,
        shape: ShapeId,
        at: usize,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Новый столбец таблицы", "Insert table column");
        let mut chosen = (0, 0);
        let edit = self.change_table(slide, shape, label, |table| {
            if at > table.widths.len() || table.widths.len() >= LIMIT {
                return Err(EditError::UnknownPlace(at));
            }
            let near = at.saturating_sub(1);
            let width = *table.widths.get(near).ok_or(EditError::UnknownPlace(at))?;
            let mut areas = areas(table);
            table.widths.insert(at, width);
            for row in &mut table.rows {
                let mut cell = row.cells[near].clone();
                clear(&mut cell);
                row.cells.insert(at, cell);
            }
            grow(&mut areas, at, by_columns);
            cover(table, &areas);
            let own = area_at(&areas, (0, at));
            chosen = (own.row, own.column);
            Ok(())
        })?;
        Ok(at_cell(edit, chosen))
    }

    pub fn remove_column(
        &self,
        slide: SlideId,
        shape: ShapeId,
        at: usize,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Удаление столбца таблицы", "Delete table column");
        let mut chosen = (0, 0);
        let edit = self.change_table(slide, shape, label, |table| {
            if at >= table.widths.len() || table.widths.len() == 1 {
                return Err(EditError::UnknownPlace(at));
            }
            let mut areas = areas(table);
            let starts = areas.iter();
            for area in starts.filter(|area| area.column == at && area.columns > 1) {
                let row = &mut table.rows[area.row];
                row.cells[at + 1] = row.cells[at].clone();
            }
            table.widths.remove(at);
            for row in &mut table.rows {
                row.cells.remove(at);
            }
            shrink(&mut areas, at, by_columns);
            cover(table, &areas);
            let own = area_at(&areas, (0, at.min(table.widths.len() - 1)));
            chosen = (own.row, own.column);
            Ok(())
        })?;
        Ok(at_cell(edit, chosen))
    }

    /// Меняет ячейку: заливку, границы, выравнивание.
    pub fn change_cell(
        &self,
        slide: SlideId,
        shape: ShapeId,
        (row, column): (usize, usize),
        change: impl FnOnce(&mut Cell),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Оформление ячейки", "Cell formatting");
        let edit = self.change_table(slide, shape, label, |table| {
            let cell = table
                .rows
                .get_mut(row)
                .and_then(|row| row.cells.get_mut(column));
            change(cell.ok_or(EditError::UnknownPlace(row))?);
            Ok(())
        })?;
        Ok(at_cell(edit, (row, column)))
    }
}

impl Presentation {
    /// Новые размеры таблицы вместе с шириной столбцов и высотой строк.
    pub fn resize_table(
        &self,
        slide: SlideId,
        shape: ShapeId,
        frame: Frame,
        table: &Table,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Размер таблицы", "Resize table");
        self.change_shape(slide, shape, label, |known| {
            known.frame = frame;
            known.own.frame = true;
            known.table = Some(table.clone());
        })
    }

    /// Объединяет прямоугольник ячеек от `from` до `to`. Текст собирается в
    /// первой.
    pub fn merge_cells(
        &self,
        slide: SlideId,
        shape: ShapeId,
        from: (usize, usize),
        to: (usize, usize),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Объединение ячеек", "Merge cells");
        let mut first = from;
        let edit = self.change_table(slide, shape, label, |table| {
            for cell in [from, to] {
                table.cell(cell).ok_or(EditError::UnknownPlace(cell.0))?;
            }
            let mut areas = areas(table);
            let (start, end) = (area_at(&areas, from), area_at(&areas, to));
            let whole = start.join(&end);
            // Прежнее объединение входит в новое только целиком.
            if start == end || areas.iter().any(|area| whole.cuts(area)) {
                return Err(EditError::NotMerged);
            }
            first = (whole.row, whole.column);
            // Поле и формула живут только на своём месте в файле.
            for at in whole.cells().filter(|at| *at != first) {
                let cell = &table.rows[at.0].cells[at.1];
                let mut runs = cell.text.iter().flat_map(|line| &line.runs);
                if let Some(run) = runs.find(|run| run.locked && !cell.is_covered) {
                    return Err(EditError::Locked(run.text.clone()));
                }
            }
            let mut text: Vec<TextParagraph> = Vec::new();
            for at in whole.cells() {
                let cell = &mut table.rows[at.0].cells[at.1];
                if !cell.is_covered {
                    let own = cell.text.iter().filter(|line| !line.is_empty());
                    let own = own
                        .cloned()
                        .map(|line| if at == first { line } else { moved(line) });
                    text.extend(own);
                }
                if at != first {
                    let source = cell.source;
                    clear(cell);
                    cell.source = source;
                }
            }
            if !text.is_empty() {
                table.rows[first.0].cells[first.1].text = text;
            }
            areas.retain(|area| !whole.contains((area.row, area.column)));
            areas.push(whole);
            cover(table, &areas);
            Ok(())
        })?;
        Ok(at_cell(edit, first))
    }

    /// Возвращает объединённой ячейке прежние границы. Текст остаётся в первой.
    pub fn split_cell(
        &self,
        slide: SlideId,
        shape: ShapeId,
        cell: (usize, usize),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Разделение ячейки", "Split cell");
        let mut first = cell;
        let edit = self.change_table(slide, shape, label, |table| {
            table.cell(cell).ok_or(EditError::UnknownPlace(cell.0))?;
            let mut areas = areas(table);
            let own = area_at(&areas, cell);
            first = (own.row, own.column);
            areas.retain(|area| *area != own);
            cover(table, &areas);
            Ok(())
        })?;
        Ok(at_cell(edit, first))
    }
}

/// Оставляет выделенной ячейку, а не всю таблицу.
fn at_cell(mut edit: SlidesTransaction, cell: (usize, usize)) -> SlidesTransaction {
    if let Some(selection) = &mut edit.selection {
        selection.cell = Some(cell);
    }
    edit
}

/// Пустая ячейка с оформлением соседней.
fn clear(cell: &mut Cell) {
    let paragraph = cell.text.first().cloned().unwrap_or_default();
    let style = paragraph.runs.first().map(|run| run.style.clone());
    let mut empty = TextParagraph::plain("");
    empty.runs[0].style = style.unwrap_or_default();
    empty.align = paragraph.align;
    cell.text = vec![empty];
    cell.source = None;
    cell.span = (1, 1);
    cell.is_covered = false;
}

/// Абзац другой ячейки: прежнего места в файле у него больше нет.
fn moved(mut line: TextParagraph) -> TextParagraph {
    line.origin = None;
    for run in &mut line.runs {
        run.origin = None;
        run.link = run.link.take().filter(|link| *link != Link::Blocked);
    }
    line
}
