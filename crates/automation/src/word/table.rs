//! Таблицы: строки, столбцы, ячейки и границы.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_writer::{
    Axis, BorderSide, CellArea, LayoutEdit, OBJECT, Place as Home, Position, Selection, Table,
};

use super::Word;
use super::place::touched;
use super::thing::{Grid, Place, Span, Thing};
use super::write::selection;
use crate::color;
use crate::given::{arranged, given as present, needed, nothing, place, truth, whole};

const LOOK: Phrase = Phrase::new(
    "у таблиц документа меняются только границы, ширина столбцов и повтор заголовка",
    "only borders, column widths and header rows of document tables can be changed",
);
const NEARBY: Phrase = Phrase::new("место не в таблице", "this place is not in a table");
const SIDES: [(i64, BorderSide); 6] = [
    (-1, BorderSide::Top),
    (-2, BorderSide::Left),
    (-3, BorderSide::Bottom),
    (-4, BorderSide::Right),
    (-5, BorderSide::Horizontal),
    (-6, BorderSide::Vertical),
];

fn home(home: Home) -> Option<(usize, u32, u32)> {
    match home {
        Home::Cell { table, row, column } => Some((table as usize, row, column)),
        Home::Body => None,
    }
}

fn everything(table: &Table) -> CellArea {
    CellArea {
        row: 0,
        column: 0,
        rows: table.rows,
        columns: table.columns,
    }
}

/// Ячейки прямоугольника строка за строкой.
fn cells(table: &Table, area: CellArea) -> Vec<(u32, u32)> {
    let rows = table.layout().into_iter().enumerate();
    rows.flat_map(|(row, own)| own.into_iter().filter(move |own| own.row == row as u32))
        .map(|own| (own.row, own.column))
        .filter(|(row, column)| area.contains(*row, *column))
        .collect()
}

impl Word {
    fn table(&self, own: &Grid) -> Result<(usize, &Table), Fault> {
        let number = own.0.get().ok_or_else(|| self.gone())?;
        let table = self.model().tables.get(number);
        table.map(|own| (number, own)).ok_or_else(|| self.gone())
    }

    /// Таблицы отрезка без вложенных.
    fn tables(&self, span: Span) -> Vec<usize> {
        let model = self.model();
        let mut output: Vec<usize> = Vec::new();
        for own in &model.paragraphs()[touched(model, span)] {
            if let Some((number, ..)) = home(own.place) {
                let number = model.outer_table(number as u32) as usize;
                if output.last() != Some(&number) && !output.contains(&number) {
                    output.push(number);
                }
            }
        }
        output
    }

    pub(super) fn of_tables(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let known = self.tables(own.span());
        match member {
            "count" => Ok(Value::count(known.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(needed(present(&index))?, known.len())?;
                Ok(Thing::Table(self.grid(known[index])).value())
            }
            "add" => {
                let [at, rows, columns, _, _] = arranged(
                    given,
                    [
                        "range",
                        "numrows",
                        "numcolumns",
                        "defaulttablebehavior",
                        "autofitbehavior",
                    ],
                )?;
                let at = self.place_of(needed(present(&at))?)?;
                let count = |own: &Value| -> Result<u32, Fault> {
                    let own = needed(whole(own)?)?;
                    u32::try_from(own).map_err(|_| Fault::ARGUMENT)
                };
                let (rows, columns) = (count(&rows)?, count(&columns)?);
                let mut span = at.span();
                if !span.is_caret() {
                    span = self.write(span, "")?;
                }
                let own = self.insert_table(Span::caret(span.end), rows, columns, &[])?;
                Ok(Thing::Table(own).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn insert_table(
        &mut self,
        at: Span,
        rows: u32,
        columns: u32,
        values: &[Vec<String>],
    ) -> Result<Grid, Fault> {
        let edit = self
            .model()
            .insert_table(&selection(at), rows, columns, values);
        let edit = edit.map_err(|error| self.wrong(&error))?;
        let first = edit.selection.as_ref().map(|own| own.head.paragraph);
        self.upset(|own| own.commit(Ok(edit)))?;
        let own = first.and_then(|id| self.model().paragraph(id).ok());
        let (number, ..) = own.and_then(|own| home(own.place)).ok_or(Fault::OBJECT)?;
        Ok(self.grid(number))
    }

    /// Абзацы прямоугольника ячеек.
    fn area_span(&self, number: usize, area: CellArea) -> Result<Span, Fault> {
        let own = self.model().paragraphs().iter().filter(|own| {
            home(own.place)
                .is_some_and(|(table, row, column)| table == number && area.contains(row, column))
        });
        let mut own = own.map(super::place::paragraph);
        let first = own.next().ok_or_else(|| self.gone())?;
        let last = own.next_back().unwrap_or(first);
        Ok(Span {
            start: first.start,
            ..last
        })
    }

    /// Ячейка по номеру строки и порядку в строке, как считает Word.
    fn cell_at(&self, table: &Table, row: i64, column: i64) -> Result<(u32, u32), Fault> {
        let at = |own: i64| usize::try_from(own - 1).ok();
        let row = at(row).and_then(|row| Some((row, table.layout().into_iter().nth(row)?)));
        let found = row.and_then(|(row, cells)| {
            let own = *cells.get(at(column)?)?;
            (own.row as usize == row).then_some((own.row, own.column))
        });
        found.ok_or_else(|| {
            self.unsupported(Phrase::new(
                "такой ячейки в таблице нет",
                "the table has no such cell",
            ))
        })
    }

    fn picked(&self, span: Span) -> Result<(usize, CellArea), Fault> {
        let chosen = self.model().selected_cells(&selection(span));
        let (number, from, to) = chosen.ok_or_else(|| self.unsupported(NEARBY))?;
        let (first, last) = (
            (from.0.min(to.0), from.1.min(to.1)),
            (from.0.max(to.0), from.1.max(to.1)),
        );
        let area = CellArea {
            row: first.0,
            column: first.1,
            rows: last.0 - first.0 + 1,
            columns: last.1 - first.1 + 1,
        };
        Ok((number, area))
    }

    /// `Cells`, `Rows` и `Columns` отрезка.
    pub(super) fn table_part(&mut self, span: Span, member: &str) -> Result<Thing, Fault> {
        let (number, area) = self.picked(span)?;
        let own = self.grid(number);
        Ok(match member {
            "rows" => Thing::Rows(own, Some((area.row, area.rows))),
            "columns" => Thing::Columns(own, Some((area.column, area.columns))),
            _ => Thing::Cells(own, area),
        })
    }

    pub(super) fn of_table(
        &mut self,
        own: &Grid,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (number, table) = self.table(own)?;
        let list = |word: &mut Self, list: Thing| match given.is_empty() {
            true => Ok(list.value()),
            false => word.member(&list, "item", given),
        };
        match member {
            "rows" => list(self, Thing::Rows(own.clone(), None)),
            "columns" => list(self, Thing::Columns(own.clone(), None)),
            "borders" => list(self, Thing::Borders(own.clone())),
            "range" => {
                nothing(given)?;
                let span = self.area_span(number, everything(table))?;
                Ok(self.shown(span))
            }
            "cell" => {
                let [row, column] = arranged(given, ["row", "column"])?;
                let (row, column) = (needed(whole(&row)?)?, needed(whole(&column)?)?);
                let (row, column) = self.cell_at(table, row, column)?;
                Ok(Thing::Cell(own.clone(), row, column).value())
            }
            "uniform" => Ok(Value::Boolean(table.spans.is_empty())),
            "nestinglevel" => Ok(Value::Long(if table.place == Home::Body { 1 } else { 2 })),
            "tables" => {
                let nested = self.model().tables.iter();
                let count = nested.filter(|own| home(own.place).is_some_and(|own| own.0 == number));
                Ok(Value::count(count.count()))
            }
            "style" => Ok(Value::from(match table.borders.visible() {
                Some(true) => "Table Grid",
                _ => "Table Normal",
            })),
            "allowautofit"
            | "applystyleheadingrows"
            | "applystylefirstcolumn"
            | "applystylelastrow"
            | "applystylelastcolumn"
            | "applystylerowbands"
            | "applystylecolumnbands" => {
                Ok(self.switches.get(member).unwrap_or(Value::Boolean(true)))
            }
            "title" | "descr" => Ok(Value::from("")),
            "select" => {
                nothing(given)?;
                let span = self.area_span(number, everything(table))?;
                self.choose(span);
                Ok(Value::Empty)
            }
            "delete" => {
                nothing(given)?;
                self.remove_table(number)?;
                Ok(Value::Empty)
            }
            "autofitbehavior" => {
                let [kind] = arranged(given, ["behavior"])?;
                match needed(whole(&kind)?)? {
                    0 => Ok(Value::Empty),
                    _ => Err(self.unsupported(LOOK)),
                }
            }
            "sort" | "sortascending" | "sortdescending" | "converttotext" | "split"
            | "autoformat" | "updateautoformat" | "shading" => Err(self.unsupported(LOOK)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn remove_table(&mut self, number: usize) -> Result<(), Fault> {
        let edit = self.model().remove_table(number);
        self.upset(|own| own.commit(edit))
    }

    pub(super) fn set_table(
        &mut self,
        own: &Grid,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let (number, _) = self.table(own)?;
        match member {
            "style" => {
                let name = self.text(value)?.to_lowercase();
                let is_visible = match name.as_str() {
                    "table grid" | "сетка таблицы" => true,
                    "table normal" | "обычная таблица" => false,
                    _ => {
                        return Err(self.unsupported(Phrase::new(
                            "из стилей таблиц макросу доступны «Сетка таблицы» и «Обычная таблица»",
                            "only the Table Grid and Table Normal styles are available to macros",
                        )));
                    }
                };
                let edit = self.model().set_table_borders(number, is_visible);
                self.commit(edit)
            }
            // Без стиля таблицы эти признаки ничего не меняют.
            "allowautofit"
            | "applystyleheadingrows"
            | "applystylefirstcolumn"
            | "applystylelastrow"
            | "applystylelastcolumn"
            | "applystylerowbands"
            | "applystylecolumnbands" => {
                self.switches.set(member, value.clone());
                Ok(())
            }
            "title" | "descr" | "preferredwidth" | "preferredwidthtype" | "leftpadding"
            | "rightpadding" | "toppadding" | "bottompadding" | "spacing" => {
                Err(self.unsupported(LOOK))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Строки или столбцы таблицы.
    pub(super) fn of_lines(
        &mut self,
        own: &Grid,
        (axis, part): (Axis, Option<(u32, u32)>),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (number, table) = self.table(own)?;
        let total = table.count(axis);
        let (first, count) = part.unwrap_or((0, total));
        let first = first.min(total);
        let count = count.min(total - first);
        let line = |at: u32| match axis {
            Axis::Rows => Thing::Row(own.clone(), at).value(),
            Axis::Columns => Thing::Column(own.clone(), at).value(),
        };
        match member {
            "count" => Ok(Value::count(count as usize)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(needed(present(&index))?, count as usize)?;
                Ok(line(first + index as u32))
            }
            "first" => Ok(line(first)),
            "last" => Ok(line((first + count).saturating_sub(1))),
            "add" => {
                let [before] = arranged(given, ["before"])?;
                let at = match present(&before).map(|own| own.foreign::<Thing>()) {
                    None => total,
                    Some(Some(Thing::Row(_, at))) if axis == Axis::Rows => *at,
                    Some(Some(Thing::Column(_, at))) if axis == Axis::Columns => *at,
                    Some(_) => return Err(Fault::TYPE),
                };
                self.add_lines(number, axis, at, 1)?;
                Ok(line(at))
            }
            "delete" => {
                nothing(given)?;
                self.remove_lines(number, axis, first, count)?;
                Ok(Value::Empty)
            }
            "select" => {
                nothing(given)?;
                let mut area = everything(table);
                match axis {
                    Axis::Rows => (area.row, area.rows) = (first, count),
                    Axis::Columns => (area.column, area.columns) = (first, count),
                }
                let span = self.area_span(number, area)?;
                self.choose(span);
                Ok(Value::Empty)
            }
            "width" if axis == Axis::Columns => self.of_line(own, (axis, first), "width", given),
            "headingformat" if axis == Axis::Rows => {
                self.of_line(own, (axis, first), "headingformat", given)
            }
            "alignment" | "leftindent" | "heightrule" | "height" | "wraparoundtext" => {
                Ok(Value::Long(0))
            }
            "allowbreakacrosspages" => Ok(Value::Long(-1)),
            "autofit" | "distributewidth" | "distributeheight" | "converttotext" => {
                Err(self.unsupported(LOOK))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_lines(
        &mut self,
        own: &Grid,
        (axis, part): (Axis, Option<(u32, u32)>),
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let (_, table) = self.table(own)?;
        let (first, count) = part.unwrap_or((0, table.count(axis)));
        if member == "headingformat" {
            let last = (first + count).saturating_sub(1);
            return self.set_line(own, (axis, last), member, value);
        }
        for at in first..first + count {
            self.set_line(own, (axis, at), member, value)?;
        }
        Ok(())
    }

    fn add_lines(&mut self, number: usize, axis: Axis, at: u32, count: u32) -> Result<(), Fault> {
        let edit = self.model().insert_table_lines(number, axis, at, count);
        self.upset(|own| own.commit(edit))
    }

    fn remove_lines(
        &mut self,
        number: usize,
        axis: Axis,
        at: u32,
        count: u32,
    ) -> Result<(), Fault> {
        let total = self.model().tables.get(number).map(|own| own.count(axis));
        // Без последней строки таблицы не остаётся.
        if total == Some(count) {
            return self.remove_table(number);
        }
        let edit = self.model().remove_table_lines(number, axis, at, count);
        self.upset(|own| own.commit(edit))
    }

    pub(super) fn of_line(
        &mut self,
        own: &Grid,
        (axis, at): (Axis, u32),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (number, table) = self.table(own)?;
        let total = table.count(axis);
        if at >= total {
            return Err(self.gone());
        }
        let mut area = everything(table);
        match axis {
            Axis::Rows => (area.row, area.rows) = (at, 1),
            Axis::Columns => (area.column, area.columns) = (at, 1),
        }
        let line = |at: u32| match axis {
            Axis::Rows => Thing::Row(own.clone(), at).value(),
            Axis::Columns => Thing::Column(own.clone(), at).value(),
        };
        match member {
            "cells" => {
                let own = Thing::Cells(own.clone(), area);
                match given.is_empty() {
                    true => Ok(own.value()),
                    false => self.member(&own, "item", given),
                }
            }
            "index" => Ok(Value::count(at as usize + 1)),
            "isfirst" => Ok(Value::Boolean(at == 0)),
            "islast" => Ok(Value::Boolean(at + 1 == total)),
            "next" => Ok(match at + 1 < total {
                true => line(at + 1),
                false => Value::NOTHING,
            }),
            "previous" => Ok(match at.checked_sub(1) {
                Some(at) => line(at),
                None => Value::NOTHING,
            }),
            "range" if axis == Axis::Rows => {
                let span = self.area_span(number, area)?;
                Ok(self.shown(span))
            }
            "headingformat" if axis == Axis::Rows => {
                let is_heading = at < table.heading_rows();
                Ok(Value::Long(if is_heading { -1 } else { 0 }))
            }
            "width" if axis == Axis::Columns => {
                let own = table.widths.get(at as usize).copied().unwrap_or(0);
                Ok(Value::Single(own as f32 / 20.0))
            }
            "setwidth" if axis == Axis::Columns => {
                let [width, _] = arranged(given, ["columnwidth", "rulerstyle"])?;
                let width = needed(present(&width))?.clone();
                self.set_line(own, (axis, at), "width", &width)?;
                Ok(Value::Empty)
            }
            "select" => {
                nothing(given)?;
                let span = self.area_span(number, area)?;
                self.choose(span);
                Ok(Value::Empty)
            }
            "delete" => {
                nothing(given)?;
                self.remove_lines(number, axis, at, 1)?;
                Ok(Value::Empty)
            }
            "height" | "heightrule" | "alignment" => Ok(Value::Long(0)),
            "allowbreakacrosspages" => Ok(Value::Long(-1)),
            "borders" | "shading" | "setheight" | "autofit" | "sort" => Err(self.unsupported(LOOK)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_line(
        &mut self,
        own: &Grid,
        (axis, at): (Axis, u32),
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let (number, table) = self.table(own)?;
        match (axis, member) {
            (Axis::Rows, "headingformat") => {
                // Повторяются строки с первой, поэтому признак меняет их число.
                let count = match self.truth(value)? {
                    true => table.heading_rows().max(at + 1),
                    false => table.heading_rows().min(at),
                };
                let edit = self.model().set_heading_rows(number, count);
                self.commit(edit)
            }
            (Axis::Columns, "width" | "preferredwidth") => {
                let width = self.number(value)? * 20.0;
                if !(0.0..=31_680.0).contains(&width) {
                    return Err(Fault::ARGUMENT);
                }
                let area = CellArea {
                    row: 0,
                    column: at,
                    rows: table.rows,
                    columns: 1,
                };
                let at = self.area_span(number, area)?.start;
                let change = LayoutEdit::ColumnWidth(width.round() as i32);
                let edit = self.model().layout_edit(&Selection::caret(at), &change);
                self.commit(edit)
            }
            (Axis::Columns, "preferredwidthtype") => match value.whole()? {
                1 | 3 => Ok(()),
                _ => Err(self.unsupported(LOOK)),
            },
            (Axis::Rows, "allowbreakacrosspages" | "alignment" | "leftindent" | "heightrule")
                if matches!(value.whole()?, 0 | -1) =>
            {
                Ok(())
            }
            (_, "height" | "heightrule" | "allowbreakacrosspages" | "alignment" | "leftindent") => {
                Err(self.unsupported(LOOK))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_cells(
        &mut self,
        own: &Grid,
        area: CellArea,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (number, table) = self.table(own)?;
        let known = cells(table, area);
        match member {
            "count" => Ok(Value::count(known.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(needed(present(&index))?, known.len())?;
                let (row, column) = known[index];
                Ok(Thing::Cell(own.clone(), row, column).value())
            }
            "merge" => {
                nothing(given)?;
                let to = (area.row + area.rows - 1, area.column + area.columns - 1);
                self.join(number, (area.row, area.column), to)?;
                Ok(Value::Empty)
            }
            "delete" => {
                let [shift] = arranged(given, ["shiftcells"])?;
                match whole(&shift)?.unwrap_or(0) {
                    2 => self.remove_lines(number, Axis::Rows, area.row, area.rows)?,
                    3 => self.remove_lines(number, Axis::Columns, area.column, area.columns)?,
                    _ => {
                        return Err(self.unsupported(Phrase::new(
                            "из таблицы удаляются только целые строки и столбцы",
                            "only whole rows and columns can be deleted from a table",
                        )));
                    }
                }
                Ok(Value::Empty)
            }
            "shading" | "borders" | "verticalalignment" | "distributewidth"
            | "distributeheight" | "autofit" | "split" | "setwidth" => Err(self.unsupported(LOOK)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn join(&mut self, number: usize, from: (u32, u32), to: (u32, u32)) -> Result<(), Fault> {
        let edit = self.model().merge_cells(number, from, to);
        self.upset(|own| own.commit(edit))
    }

    pub(super) fn of_cell(
        &mut self,
        own: &Grid,
        at: (u32, u32),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (number, table) = self.table(own)?;
        if at.0 >= table.rows || at.1 >= table.columns {
            return Err(self.gone());
        }
        let area = table.area_at(at.0, at.1);
        match member {
            "range" => {
                nothing(given)?;
                let span = self.area_span(number, area)?;
                Ok(self.shown(span))
            }
            "rowindex" => Ok(Value::count(area.row as usize + 1)),
            "columnindex" => {
                let row = table.layout().into_iter().nth(area.row as usize);
                let mut row = row.unwrap_or_default().into_iter();
                let index = row.position(|own| own.column == area.column);
                Ok(Value::count(index.map_or(0, |at| at + 1)))
            }
            "row" => Ok(Thing::Row(own.clone(), area.row).value()),
            "column" => Ok(Thing::Column(own.clone(), area.column).value()),
            "next" | "previous" => {
                let all = cells(table, everything(table));
                let index = all.iter().position(|own| *own == (area.row, area.column));
                let index = index.and_then(|index| match member {
                    "next" => index.checked_add(1),
                    _ => index.checked_sub(1),
                });
                let next = index.and_then(|index| all.get(index));
                Ok(next.map_or(Value::NOTHING, |(row, column)| {
                    Thing::Cell(own.clone(), *row, *column).value()
                }))
            }
            "width" => {
                let from = area.column as usize;
                let own = table.widths.get(from..from + area.columns as usize);
                let own: u32 = own.unwrap_or_default().iter().sum();
                Ok(Value::Single(own as f32 / 20.0))
            }
            "select" => {
                nothing(given)?;
                let span = self.area_span(number, area)?;
                self.choose(span);
                Ok(Value::Empty)
            }
            "merge" => {
                let [to] = arranged(given, ["mergeto"])?;
                let to = match needed(present(&to))?.foreign::<Thing>() {
                    Some(Thing::Cell(other, row, column)) if other == own => {
                        let last = table.area_at(*row, *column);
                        (last.row + last.rows - 1, last.column + last.columns - 1)
                    }
                    _ => return Err(Fault::TYPE),
                };
                let from = (area.row.min(to.0), area.column.min(to.1));
                let far = (area.row.max(to.0), area.column.max(to.1));
                self.join(number, from, far)?;
                Ok(Value::Empty)
            }
            "split" => {
                let [rows, columns] = arranged(given, ["numrows", "numcolumns"])?;
                let own = |value: &Value, usual: u32| -> Result<bool, Fault> {
                    Ok(whole(value)?.is_none_or(|own| own == i64::from(usual)))
                };
                // Делится только то, что раньше объединили.
                if !area.is_merged() || !own(&rows, area.rows)? || !own(&columns, area.columns)? {
                    return Err(self.unsupported(Phrase::new(
                        "ячейка делится только на те части, из которых её объединили",
                        "a cell can only be split into the parts it was merged from",
                    )));
                }
                let edit = self.model().split_cell(number, (area.row, area.column));
                self.upset(|own| own.commit(edit))?;
                Ok(Value::Empty)
            }
            "delete" => self.of_cells(own, area, member, given),
            "verticalalignment" | "height" => Ok(Value::Long(0)),
            "shading" | "borders" | "fittext" | "wordwrap" | "formula" | "autosum"
            | "setheight" => Err(self.unsupported(LOOK)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_cell(
        &mut self,
        own: &Grid,
        at: (u32, u32),
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "width" => self.set_line(own, (Axis::Columns, at.1), member, value),
            // Значение по умолчанию: текст у верхнего края.
            "verticalalignment" if value.whole()? == 0 => Ok(()),
            "verticalalignment" | "height" | "heightrule" | "leftpadding" | "rightpadding"
            | "toppadding" | "bottompadding" => Err(self.unsupported(LOOK)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_borders(
        &mut self,
        own: &Grid,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (_, table) = self.table(own)?;
        let line = |sides: &[BorderSide]| {
            let mut own = sides.iter();
            let is_on = own.all(|side| table.borders.side(*side) == Some(true));
            Ok(Value::Long(i32::from(is_on)))
        };
        match member {
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = needed(whole(&index)?)?;
                let side = SIDES.iter().find(|(own, _)| *own == index);
                let (_, side) = side.ok_or_else(|| self.unsupported(LOOK))?;
                Ok(Thing::Border(own.clone(), *side).value())
            }
            "enable" => Ok(Value::Long(match table.borders.visible() {
                Some(true) => -1,
                _ => 0,
            })),
            "count" => Ok(Value::count(SIDES.len())),
            "insidelinestyle" => line(&[BorderSide::Horizontal, BorderSide::Vertical]),
            "outsidelinestyle" => line(&[
                BorderSide::Top,
                BorderSide::Left,
                BorderSide::Bottom,
                BorderSide::Right,
            ]),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_borders(
        &mut self,
        own: &Grid,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let inner = [BorderSide::Horizontal, BorderSide::Vertical];
        let outer = [
            BorderSide::Top,
            BorderSide::Left,
            BorderSide::Bottom,
            BorderSide::Right,
        ];
        let (sides, member): (&[BorderSide], &str) = match member {
            "enable" => {
                let (number, _) = self.table(own)?;
                let is_on = truth(value, self.locale())?.unwrap_or(false);
                let edit = self.model().set_table_borders(number, is_on);
                return self.commit(edit);
            }
            "insidelinestyle" => (&inner, "linestyle"),
            "outsidelinestyle" => (&outer, "linestyle"),
            "insidelinewidth" => (&inner, "linewidth"),
            "outsidelinewidth" => (&outer, "linewidth"),
            "insidecolor" => (&inner, "color"),
            "outsidecolor" => (&outer, "color"),
            // Тени и расстояния у границ таблицы нет.
            "shadow" if !self.truth(value)? => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        };
        for side in sides {
            self.set_border(own, *side, member, value)?;
        }
        Ok(())
    }

    pub(super) fn of_border(
        &mut self,
        own: &Grid,
        side: BorderSide,
        member: &str,
    ) -> Result<Value, Fault> {
        let (_, table) = self.table(own)?;
        let is_on = table.borders.side(side) == Some(true);
        let style = table.border_styles[side as usize];
        Ok(match member {
            "" | "linestyle" => Value::Long(i32::from(is_on)),
            "visible" => Value::Boolean(is_on),
            "linewidth" => Value::Long(i32::from(style.eighths)),
            "color" => style
                .color
                .map_or(Value::Long(-16_777_216), color::to_value),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_border(
        &mut self,
        own: &Grid,
        side: BorderSide,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let (number, table) = self.table(own)?;
        let is_on = table.borders.side(side) == Some(true);
        let visible = match member {
            "linestyle" => Some(match value.whole()? {
                0 => false,
                1 => true,
                _ => {
                    return Err(self.unsupported(Phrase::new(
                        "граница таблицы бывает только сплошной линией",
                        "a table border can only be a solid line",
                    )));
                }
            }),
            "visible" => Some(self.truth(value)?),
            _ => None,
        };
        if let Some(visible) = visible {
            let edit = self.model().set_border(number, Some(side), visible);
            return self.commit(edit);
        }
        let model = self.model();
        let edit = match member {
            "linewidth" => {
                let own = u8::try_from(value.whole()?).map_err(|_| Fault::ARGUMENT)?;
                model.style_border(number, side, None, Some(own))
            }
            "color" | "colorindex" => {
                let own = value.whole()?;
                let is_automatic = own == -16_777_216 || (member == "colorindex" && own == 0);
                match (is_automatic, is_on) {
                    // Автоматический цвет и так чёрный.
                    (true, _) => return Ok(()),
                    (false, _) if member == "color" => {
                        let color = color::from_value(value)?;
                        model.style_border(number, side, Some(color), None)
                    }
                    _ => return Err(self.unsupported(LOOK)),
                }
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.commit(edit)
    }

    /// `ConvertToTable`: абзацы становятся строками таблицы.
    pub(super) fn converted(&mut self, own: &Place, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 16] = [
            "separator",
            "numrows",
            "numcolumns",
            "initialcolumnwidth",
            "format",
            "applyborders",
            "applyshading",
            "applyfont",
            "applycolor",
            "applyheadingrows",
            "applylastrow",
            "applyfirstcolumn",
            "applylastcolumn",
            "autofit",
            "autofitbehavior",
            "defaulttablebehavior",
        ];
        let [separator, _, columns, ..] = arranged(given, NAMES)?;
        let separator = match present(&separator) {
            None => Some('\t'),
            Some(Value::Text(own)) => own.chars().next(),
            Some(own) => match own.whole()? {
                0 => None,
                1 => Some('\t'),
                2 | 3 => Some(','),
                _ => return Err(Fault::ARGUMENT),
            },
        };
        let wanted = whole(&columns)?.and_then(|own| usize::try_from(own).ok());
        let span = own.span();
        let model = self.model();
        let range = touched(model, span);
        let source = &model.paragraphs()[range.clone()];
        let is_plain = |own: &ro_writer::Paragraph| {
            own.place == Home::Body && !own.text().contains(OBJECT) && own.section.is_none()
        };
        if !source.iter().all(is_plain) {
            return Err(self.unsupported(Phrase::new(
                "в таблицу превращается только текст без рисунков, полей и других таблиц",
                "only text without pictures, fields and other tables can become a table",
            )));
        }
        let lines = source.iter().map(|own| own.text().replace('\n', " "));
        let mut values: Vec<Vec<String>> = match separator {
            Some(sign) => lines
                .map(|own| own.split(sign).map(str::to_owned).collect())
                .collect(),
            None => {
                let all: Vec<String> = lines.collect();
                let width = wanted.unwrap_or(1).max(1);
                all.chunks(width).map(<[String]>::to_vec).collect()
            }
        };
        let width = values.iter().map(Vec::len).max().unwrap_or(1);
        let width = wanted.unwrap_or(width).max(width);
        for row in &mut values {
            row.resize(width, String::new());
        }
        let (rows, columns) = (
            u32::try_from(values.len()).map_err(|_| Fault::ARGUMENT)?,
            u32::try_from(width).map_err(|_| Fault::ARGUMENT)?,
        );
        let last = source.last().map(|own| own.id).ok_or(Fault::OBJECT)?;
        let first = source.first().map(|own| own.id).ok_or(Fault::OBJECT)?;
        let at = Span::caret(Position::new(last, 0));
        let grid = self.insert_table(at, rows, columns, &values)?;
        let at = format!("{first}:{last}");
        self.upset(|own| own.edit(&ro_commands::Edit::Delete { at }))?;
        Ok(Thing::Table(grid).value())
    }
}
