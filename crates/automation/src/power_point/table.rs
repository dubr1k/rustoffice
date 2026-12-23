//! Таблица слайда: строки, столбцы, ячейки и границы.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::{Selection, Table, TextPlace};

use super::thing::{At, Home, Painted, Stroke, Thing};
use super::{PowerPoint, emu, points, state};
use crate::given::{arranged, given as present, needed, nothing, place, whole};

impl PowerPoint {
    fn table(&self, at: At) -> Result<&Table, Fault> {
        self.shape(at)?.table.as_ref().ok_or(Fault::OBJECT)
    }

    fn cell_at((slide, shape): At, row: usize, column: usize) -> TextPlace {
        TextPlace {
            slide,
            shape,
            cell: Some((row, column)),
        }
    }

    pub(super) fn of_table(
        &mut self,
        at: At,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.table(at)?;
        let (rows, columns) = (own.rows.len(), own.widths.len());
        match member {
            "rows" => match given.is_empty() {
                true => Ok(Thing::Rows(at).value()),
                false => self.of_rows(at, "item", given),
            },
            "columns" => match given.is_empty() {
                true => Ok(Thing::Columns(at).value()),
                false => self.of_columns(at, "item", given),
            },
            "cell" => {
                let [row, column] = arranged(given, ["row", "column"])?;
                let row = place(needed(present(&row))?, rows)?;
                let column = place(needed(present(&column))?, columns)?;
                Ok(Thing::Cell(Self::cell_at(at, row, column)).value())
            }
            "firstrow" => Ok(state(Some(own.parts.first_row))),
            "lastrow" => Ok(state(Some(own.parts.last_row))),
            "firstcol" => Ok(state(Some(own.parts.first_column))),
            "lastcol" => Ok(state(Some(own.parts.last_column))),
            "horizbanding" => Ok(state(Some(own.parts.banded_rows))),
            "vertbanding" => Ok(state(Some(own.parts.banded_columns))),
            "parent" => Ok(Thing::Shape(at).value()),
            "style" => {
                let mut all = self.model().table_styles.iter();
                let name = all.find(|known| known.id == own.style);
                Ok(Value::from(name.map_or("", |own| own.name.as_str())))
            }
            "applystyle" => {
                let [id, _] = arranged(given, ["styleid", "saveformatting"])?;
                let id = self.text_of(needed(present(&id))?)?;
                let mut all = self.model().table_styles.iter();
                let known = all.find(|own| own.id.eq_ignore_ascii_case(&id));
                let known = known.map(|own| own.id.clone()).ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "в презентации нет такого стиля таблицы",
                        "the presentation has no such table style",
                    ))
                })?;
                self.restructure(at, |table| table.style = known)?;
                Ok(Value::Empty)
            }
            "scaleproportionally" => {
                let [scale] = arranged(given, ["scale"])?;
                let scale = self.number(needed(present(&scale))?)?;
                if !(0.01..=100.0).contains(&scale) {
                    return Err(Fault::ARGUMENT);
                }
                let mut frame = self.shape(at)?.frame;
                frame.width = (frame.width as f64 * scale).round() as i64;
                frame.height = (frame.height as f64 * scale).round() as i64;
                self.place(at, frame)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Меняет таблицу и рамку фигуры по её столбцам и строкам.
    fn restructure(&mut self, at: At, change: impl FnOnce(&mut Table)) -> Result<(), Fault> {
        let mut table = self.table(at)?.clone();
        change(&mut table);
        let mut frame = self.shape(at)?.frame;
        frame.width = table.widths.iter().sum();
        frame.height = table.rows.iter().map(|own| own.height).sum();
        let label = Phrase::new("Таблица", "Table");
        let edit = self.model().change_shape(at.0, at.1, label, |shape| {
            shape.frame = frame;
            shape.table = Some(table);
        });
        self.commit(edit).map(|_| ())
    }

    pub(super) fn set_table(&mut self, at: At, member: &str, value: &Value) -> Result<(), Fault> {
        let is_on = self.truth(value)?;
        let mut parts = self.table(at)?.parts;
        let own = match member {
            "firstrow" => &mut parts.first_row,
            "lastrow" => &mut parts.last_row,
            "firstcol" => &mut parts.first_column,
            "lastcol" => &mut parts.last_column,
            "horizbanding" => &mut parts.banded_rows,
            "vertbanding" => &mut parts.banded_columns,
            _ => return Err(Fault::MEMBER.about(member)),
        };
        *own = is_on;
        self.restructure(at, |table| table.parts = parts)
    }

    pub(super) fn of_rows(
        &mut self,
        at: At,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let count = self.table(at)?.rows.len();
        match member {
            "count" => Ok(Value::count(count)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let row = place(needed(present(&index))?, count)?;
                Ok(Thing::Row(at, row).value())
            }
            "add" => {
                let [before] = arranged(given, ["beforerow"])?;
                let row = match whole(&before)? {
                    None | Some(-1) => count,
                    Some(_) => place(&before, count)?,
                };
                let edit = self.model().insert_row(at.0, at.1, row);
                self.commit(edit)?;
                Ok(Thing::Row(at, row).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_row(
        &mut self,
        at: At,
        row: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.table(at)?.rows.get(row).ok_or(Fault::SUBSCRIPT)?;
        match member {
            "height" => Ok(points(own.height)),
            "cells" => match given.is_empty() {
                true => Ok(Thing::Cells(at, row).value()),
                false => self.of_cells(at, row, "item", given),
            },
            "delete" => {
                nothing(given)?;
                let edit = self.model().remove_row(at.0, at.1, row);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "select" => {
                self.chosen = Self::cell_at(at, row, 0).selection(None);
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_row(
        &mut self,
        at: At,
        row: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if member != "height" {
            return Err(Fault::MEMBER.about(member));
        }
        let own = self.size(value)?;
        self.table(at)?.rows.get(row).ok_or(Fault::SUBSCRIPT)?;
        self.restructure(at, |table| table.rows[row].height = own)
    }

    fn size(&self, value: &Value) -> Result<i64, Fault> {
        let own = self.number(value)?;
        match (0.1..=10_000.0).contains(&own) {
            true => Ok(emu(own)),
            false => Err(Fault::ARGUMENT),
        }
    }

    pub(super) fn of_columns(
        &mut self,
        at: At,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let count = self.table(at)?.widths.len();
        match member {
            "count" => Ok(Value::count(count)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let column = place(needed(present(&index))?, count)?;
                Ok(Thing::Column(at, column).value())
            }
            "add" => {
                let [before] = arranged(given, ["beforecolumn"])?;
                let column = match whole(&before)? {
                    None | Some(-1) => count,
                    Some(_) => place(&before, count)?,
                };
                let edit = self.model().insert_column(at.0, at.1, column);
                self.commit(edit)?;
                Ok(Thing::Column(at, column).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_column(
        &mut self,
        at: At,
        column: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = *self.table(at)?.widths.get(column).ok_or(Fault::SUBSCRIPT)?;
        match member {
            "width" => Ok(points(own)),
            "delete" => {
                nothing(given)?;
                let edit = self.model().remove_column(at.0, at.1, column);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "select" => {
                self.chosen = Self::cell_at(at, 0, column).selection(None);
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_column(
        &mut self,
        at: At,
        column: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if member != "width" {
            return Err(Fault::MEMBER.about(member));
        }
        let own = self.size(value)?;
        self.table(at)?.widths.get(column).ok_or(Fault::SUBSCRIPT)?;
        self.restructure(at, |table| table.widths[column] = own)
    }

    pub(super) fn of_cells(
        &mut self,
        at: At,
        row: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let count = self.table(at)?.widths.len();
        match member {
            "count" => Ok(Value::count(count)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let column = place(needed(present(&index))?, count)?;
                Ok(Thing::Cell(Self::cell_at(at, row, column)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Ячейка, которой принадлежит место: закрытую представляет главная.
    fn home(&self, own: TextPlace) -> Result<TextPlace, Fault> {
        let at = (own.slide, own.shape);
        let table = self.table(at)?;
        let (row, column) = own.cell.ok_or(Fault::OBJECT)?;
        let known = table.cell((row, column)).ok_or(Fault::SUBSCRIPT)?;
        if !known.is_covered {
            return Ok(own);
        }
        for above in (0..=row).rev() {
            for left in (0..=column).rev() {
                let Some(cell) = table.cell((above, left)).filter(|own| !own.is_covered) else {
                    continue;
                };
                let (wide, high) = (cell.span.0 as usize, cell.span.1 as usize);
                if above + high > row && left + wide > column {
                    return Ok(Self::cell_at(at, above, left));
                }
            }
        }
        Ok(own)
    }

    pub(super) fn of_cell(
        &mut self,
        own: TextPlace,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let at = (own.slide, own.shape);
        match member {
            "shape" => Ok(Thing::CellShape(self.home(own)?).value()),
            "borders" => match given.is_empty() {
                true => Ok(Thing::Borders(own).value()),
                false => self.of_borders(own, "item", given),
            },
            "merged" => {
                let cell = own.cell.ok_or(Fault::OBJECT)?;
                let known = self.table(at)?.cell(cell).ok_or(Fault::SUBSCRIPT)?;
                let is_merged = known.is_covered || known.span.0 > 1 || known.span.1 > 1;
                Ok(state(Some(is_merged)))
            }
            "merge" => {
                let [to] = arranged(given, ["mergeto"])?;
                let Some(Thing::Cell(to)) = to.foreign::<Thing>() else {
                    return Err(Fault::TYPE);
                };
                if (to.slide, to.shape) != at {
                    return Err(Fault::ARGUMENT);
                }
                let (from, to) = (
                    own.cell.ok_or(Fault::OBJECT)?,
                    to.cell.ok_or(Fault::OBJECT)?,
                );
                let edit = self.model().merge_cells(at.0, at.1, from, to);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "split" => {
                let own = self.home(own)?;
                let edit = self
                    .model()
                    .split_cell(at.0, at.1, own.cell.ok_or(Fault::OBJECT)?);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "select" => {
                self.chosen = Selection {
                    cell: own.cell,
                    ..Selection::shape(own.slide, own.shape)
                };
                Ok(Value::Empty)
            }
            "selected" => {
                let chosen = self.chosen.place();
                Ok(state(Some(chosen == Some(own))))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// `Cell.Shape`: текст, заливка и место ячейки.
    pub(super) fn of_cell_shape(
        &mut self,
        own: TextPlace,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let at = (own.slide, own.shape);
        let (row, column) = own.cell.ok_or(Fault::OBJECT)?;
        match member {
            "textframe" => Ok(Thing::TextFrame(Home::Place(own), false).value()),
            "textframe2" => Ok(Thing::TextFrame(Home::Place(own), true).value()),
            "hastextframe" => Ok(state(Some(true))),
            "fill" => Ok(Thing::Fill(Painted::Cell(own)).value()),
            "left" | "top" | "width" | "height" => {
                let frame = self.shape(at)?.frame;
                let table = self.table(at)?;
                let known = table.cell((row, column)).ok_or(Fault::SUBSCRIPT)?;
                let (wide, high) = (known.span.0 as usize, known.span.1 as usize);
                let widths = table.widths.iter();
                let heights = table.rows.iter().map(|own| own.height);
                Ok(points(match member {
                    "left" => frame.x + widths.take(column).sum::<i64>(),
                    "top" => frame.y + heights.take(row).sum::<i64>(),
                    "width" => widths.skip(column).take(wide).sum(),
                    _ => heights.skip(row).take(high).sum(),
                }))
            }
            "type" => Ok(Value::Long(1)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_borders(
        &mut self,
        own: TextPlace,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(4)),
            "" | "item" => {
                let [side] = arranged(given, ["bordertype"])?;
                let side = match needed(whole(&side)?)? {
                    1 => 1,
                    2 => 0,
                    3 => 3,
                    4 => 2,
                    5 | 6 => {
                        return Err(self.unsupported(Phrase::new(
                            "диагональные границы макросу недоступны",
                            "diagonal borders are not available to macros",
                        )));
                    }
                    _ => return Err(Fault::ARGUMENT),
                };
                Ok(Thing::Line(Stroke::Border(own, side)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}
