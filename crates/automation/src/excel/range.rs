//! Объект `Range`: место, части и строение.

use ro_basic::value::{Object, Value};
use ro_basic::{Fault, Given};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range};
use ro_commands::Edit;
use ro_i18n::{Language, Phrase};

use super::address::{fixed, numbered};
use super::cells::chosen;
use super::thing::{Edge, Thing, Unit, Zone, moved};
use super::{Excel, data};
use crate::given::{arranged, given as present, needed, nothing, truth, whole};

const BEYOND: Phrase = Phrase::new(
    "адрес выходит за край листа",
    "the address is off the sheet",
);
const PART: Phrase = Phrase::new(
    "сдвиг части строки или столбца пока недоступен, вставляйте и удаляйте строки и столбцы целиком",
    "shifting a part of a row or a column is not available yet, insert and delete whole rows and columns",
);
/// Столько отдельных ячеек отдаёт перебор `For Each`.
const MAX_ITEMS: u64 = 1_000_000;

impl Excel {
    pub(super) fn beyond(&self) -> Fault {
        self.unsupported(BEYOND)
    }

    /// `Range(a, b)` листа или диапазона.
    pub(super) fn range(&mut self, base: &Zone, given: &[Given]) -> Result<Zone, Fault> {
        let [first, second] = arranged(given, ["cell1", "cell2"])?;
        let one = self.corner(base, needed(present(&first))?)?;
        let Some(second) = present(&second) else {
            return Ok(one);
        };
        let two = self.corner(base, second)?;
        let sheet = one.sheet;
        if sheet != two.sheet {
            return Err(self.beyond());
        }
        let (one, two) = (one.first(), two.first());
        let start = Range::new(one.start, two.start).start;
        let end = Range::new(one.end, two.end).end;
        Ok(self.zone(sheet, Range::new(start, end)))
    }

    /// Адреса отсчитываются от угла `base`: у листа это A1.
    fn corner(&self, base: &Zone, value: &Value) -> Result<Zone, Fault> {
        if let Some(Thing::Range(zone)) = value.foreign() {
            return self.current(zone);
        }
        let text = self.text(value)?;
        let zone = self.named(&text, base.sheet)?;
        let from = base.first().start;
        if from == Cell::default() {
            return Ok(zone);
        }
        let ranges = zone.ranges.iter().map(|own| {
            let (rows, columns) = (i64::from(from.row), i64::from(from.column));
            let start = moved(own.start, rows, columns)?;
            Some(Range::new(start, moved(own.end, rows, columns)?))
        });
        let ranges: Option<Vec<Range>> = ranges.collect();
        Ok(zone.with(ranges.ok_or_else(|| self.beyond())?, Unit::Cells))
    }

    /// Элемент диапазона: номер, строка со столбцом или буква столбца.
    pub(super) fn item(&self, zone: &Zone, given: &[Given]) -> Result<Zone, Fault> {
        let [row, column] = arranged(given, ["rowindex", "columnindex"])?;
        let row = self.plain(needed(present(&row))?)?;
        let Some(column) = present(&column) else {
            // `Rows("2:3")`, `Columns("B")`.
            if let (Value::Text(own), Unit::Rows | Unit::Columns) = (&row, zone.unit) {
                return self.lines(zone, own);
            }
            return zone.item(row.whole()?).ok_or_else(|| self.beyond());
        };
        let column = match self.plain(column)? {
            Value::Text(own) => match ro_calc::parse_column(&own) {
                Some(column) => i64::from(column) + 1,
                None => Value::Text(own).whole()?,
            },
            own => own.whole()?,
        };
        let found = zone.cell(row.whole()?, column);
        found.ok_or_else(|| self.beyond())
    }

    fn lines(&self, zone: &Zone, text: &str) -> Result<Zone, Fault> {
        let full = match text.contains(':') {
            true => text.to_owned(),
            false => format!("{text}:{text}"),
        };
        let own = Range::parse(&full.to_uppercase()).ok_or_else(|| self.beyond())?;
        let base = zone.first();
        let range = match zone.unit {
            Unit::Rows => Range::new(
                Cell::new(base.start.row + own.start.row, base.start.column),
                Cell::new(base.start.row + own.end.row, base.end.column),
            ),
            _ => Range::new(
                Cell::new(base.start.row, base.start.column + own.start.column),
                Cell::new(base.end.row, base.start.column + own.end.column),
            ),
        };
        if range.end.row >= MAX_ROWS || range.end.column >= MAX_COLUMNS {
            return Err(self.beyond());
        }
        Ok(zone.with(vec![range], zone.unit))
    }

    /// Элементы для `For Each`.
    pub(super) fn parts(&self, zone: &Zone) -> Result<Vec<Value>, Fault> {
        if zone.count() > MAX_ITEMS {
            return Err(Fault::MEMORY);
        }
        let unit = zone.unit;
        let range = |own: Range, unit| Thing::Range(zone.with(vec![own], unit)).value();
        Ok(match unit {
            Unit::Cells => {
                let own = zone.ranges.iter().flat_map(|own| own.cells());
                own.map(|cell| range(Range::cell(cell), Unit::Cells))
                    .collect()
            }
            _ => (1..=zone.count() as i64)
                .filter_map(|index| zone.item(index))
                .map(|own| range(own.first(), unit))
                .collect(),
        })
    }

    pub(super) fn of_areas(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(zone.ranges.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = crate::given::place(&index, zone.ranges.len())?;
                Ok(Thing::Range(zone.with(vec![zone.ranges[index]], Unit::Cells)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_range(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let shown = |zone: Zone| Ok(Thing::Range(zone).value());
        let own = zone.first();
        match member {
            "" if !given.is_empty() => shown(self.item(zone, given)?),
            "" | "value" => self.values(zone, true),
            "value2" => self.values(zone, false),
            "text" => self.shown_text(zone),
            "formula" | "formula2" => {
                self.gathered(zone, |key| self.formula_at(key, Language::English))
            }
            "formulalocal" | "formula2local" => {
                self.gathered(zone, |key| self.formula_at(key, self.language))
            }
            "formular1c1" | "formular1c1local" | "formula2r1c1" => {
                self.gathered(zone, |key| self.numbered_at(key))
            }
            "hasformula" => Ok(self.has_formula(zone)),
            "hasarray" => {
                let view = self.book().book.view(zone.key());
                Ok(Value::Boolean(view.spilled_from.is_some()))
            }
            "address" | "addresslocal" => self.written_address(zone, given),
            "row" => Ok(Value::Long(own.start.row as i32 + 1)),
            "column" => Ok(Value::Long(own.start.column as i32 + 1)),
            "count" | "countlarge" => Ok(Value::whole_number(zone.count() as i64)),
            "item" => shown(self.item(zone, given)?),
            "cells" if given.is_empty() => shown(zone.by(Unit::Cells)),
            "cells" => shown(self.item(&zone.by(Unit::Cells), given)?),
            "rows" | "columns" => {
                let unit = if member == "rows" {
                    Unit::Rows
                } else {
                    Unit::Columns
                };
                let lines = zone.by(unit);
                match given.is_empty() {
                    true => shown(lines),
                    false => shown(self.item(&lines, given)?),
                }
            }
            "range" => shown(self.range(zone, given)?),
            "areas" => {
                let areas = Thing::Areas(zone.clone());
                match given.is_empty() {
                    true => Ok(areas.value()),
                    false => self.of_areas(zone, "item", given),
                }
            }
            "worksheet" | "parent" => Ok(Thing::Sheet(zone.sheet).value()),
            "application" => Ok(Thing::Application.value()),
            "offset" => shown(self.offset(zone, given)?),
            "resize" => shown(self.resized(zone, given)?),
            "end" => {
                let [side] = arranged(given, ["direction"])?;
                let (down, right) = match self.whole(needed(present(&side))?)? {
                    -4162 => (-1, 0),
                    -4121 => (1, 0),
                    -4159 => (0, -1),
                    -4161 => (0, 1),
                    _ => return Err(Fault::ARGUMENT),
                };
                let cell = self.book().data_edge(zone.key(), down, right);
                shown(self.zone(zone.sheet, Range::cell(cell)))
            }
            "currentregion" => {
                let data = self.book().book.sheet(zone.sheet).ok_or(Fault::OBJECT)?;
                let region = data.region(own.start);
                shown(self.zone(zone.sheet, region))
            }
            "entirerow" | "entirecolumn" => {
                let is_row = member == "entirerow";
                let ranges = zone.ranges.iter().map(|own| match is_row {
                    true => Range::new(
                        Cell::new(own.start.row, 0),
                        Cell::new(own.end.row, MAX_COLUMNS - 1),
                    ),
                    false => Range::new(
                        Cell::new(0, own.start.column),
                        Cell::new(MAX_ROWS - 1, own.end.column),
                    ),
                });
                let unit = if is_row { Unit::Rows } else { Unit::Columns };
                shown(zone.with(ranges.collect(), unit))
            }
            "next" | "previous" => {
                let step = if member == "next" { 1 } else { -1 };
                let cell = moved(own.start, 0, step).ok_or_else(|| self.beyond())?;
                shown(self.zone(zone.sheet, Range::cell(cell)))
            }
            "mergecells" => Ok(self.is_merged(zone)),
            "mergearea" => {
                let layout = self.book().layout(zone.sheet);
                let area = layout.and_then(|layout| layout.merged_at(own.start));
                shown(self.zone(zone.sheet, area.unwrap_or(Range::cell(own.start))))
            }
            "merge" => {
                let [across] = arranged(given, ["across"])?;
                self.merge(zone, truth(&across, self.locale())?.unwrap_or(false))?;
                Ok(Value::Empty)
            }
            "unmerge" => {
                nothing(given)?;
                for range in &zone.ranges {
                    let edit = self.book().unmerge(&chosen(zone, *range));
                    self.commit(edit)?;
                }
                Ok(Value::Empty)
            }
            "select" | "activate" => {
                nothing(given)?;
                self.choose(zone.clone());
                Ok(Value::Boolean(true))
            }
            "delete" | "insert" => {
                self.shift(zone, member == "insert", given)?;
                Ok(Value::Boolean(true))
            }
            "clear" => {
                self.clear_contents(zone)?;
                self.clear_formats(zone)?;
                self.clear_comments(zone)?;
                self.clear_links(zone)?;
                Ok(Value::Boolean(true))
            }
            "clearcontents" => {
                self.clear_contents(zone)?;
                Ok(Value::Boolean(true))
            }
            "clearformats" => {
                self.clear_formats(zone)?;
                Ok(Value::Boolean(true))
            }
            "clearcomments" | "clearnotes" => {
                self.clear_comments(zone)?;
                Ok(Value::Empty)
            }
            "clearhyperlinks" => {
                self.clear_links(zone)?;
                Ok(Value::Empty)
            }
            "copy" | "cut" => self.take(zone, member == "cut", given),
            "pastespecial" => self.paste_special(zone, given),
            "font" => Ok(Thing::Font(zone.clone()).value()),
            "interior" => Ok(Thing::Interior(zone.clone()).value()),
            "borders" => {
                let borders = Thing::Borders(zone.clone(), Edge::All);
                match given.is_empty() {
                    true => Ok(borders.value()),
                    false => self.member(&borders, "item", given),
                }
            }
            "borderaround" => self.border_around(zone, given),
            "validation" => Ok(Thing::Validation(zone.clone()).value()),
            "formatconditions" => match given.is_empty() {
                true => Ok(Thing::Conditions(zone.clone()).value()),
                false => self.of_conditions(zone, "item", given),
            },
            "hyperlinks" => match given.is_empty() {
                true => Ok(Thing::Links(zone.clone()).value()),
                false => self.of_links(zone, "item", given),
            },
            "comment" => Ok(self.comment(zone.key())),
            "addcomment" => self.add_comment(zone, given),
            "listobject" => Ok(self.table_at(zone.key())),
            "name" => self.name_of(zone),
            "calculate" | "dirty" => {
                let edit = self.book().calculate(false, None);
                self.commit(Ok(edit))?;
                Ok(Value::Empty)
            }
            "autofit" => {
                self.auto_fit(zone)?;
                Ok(Value::Boolean(true))
            }
            "find" | "findnext" | "findprevious" | "replace" | "sort" | "autofilter"
            | "autofill" | "filldown" | "fillup" | "fillright" | "fillleft"
            | "removeduplicates" | "specialcells" | "texttocolumns" => {
                self.of_data(zone, member, given)
            }
            _ => self.look(zone, member),
        }
    }

    fn shown_text(&self, zone: &Zone) -> Result<Value, Fault> {
        let shown = |cell| {
            let key = CellKey::new(zone.sheet, cell);
            self.book().shown(key, self.language).text
        };
        let own = self.inside(zone);
        let first = shown(own.first().start);
        // Разный текст в ячейках даёт Null.
        let is_same = own.count() <= MAX_ITEMS
            && own
                .ranges
                .iter()
                .flat_map(|own| own.cells())
                .all(|cell| shown(cell) == first);
        Ok(if is_same {
            Value::text(first)
        } else {
            Value::Null
        })
    }

    fn has_formula(&self, zone: &Zone) -> Value {
        let own = self.inside(zone);
        let mut cells = own.ranges.iter().flat_map(|own| own.cells()).map(|cell| {
            let view = self.book().book.view(CellKey::new(zone.sheet, cell));
            view.formula.is_some()
        });
        let first = cells.next().unwrap_or(false);
        match cells.all(|own| own == first) {
            true => Value::Boolean(first),
            false => Value::Null,
        }
    }

    fn is_merged(&self, zone: &Zone) -> Value {
        let merged = self
            .book()
            .layout(zone.sheet)
            .map(|own| own.merged.as_slice());
        let merged = merged.unwrap_or_default();
        let own = zone.first();
        let mut touched = merged.iter().filter_map(|known| known.intersection(&own));
        match touched.next() {
            None => Value::Boolean(false),
            Some(part) if part == own => Value::Boolean(true),
            Some(_) => Value::Null,
        }
    }

    fn written_address(&self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 5] = [
            "rowabsolute",
            "columnabsolute",
            "referencestyle",
            "external",
            "relativeto",
        ];
        let [row, column, style, external, home] = arranged(given, NAMES)?;
        let locale = self.locale();
        let is_fixed = (
            truth(&row, locale)?.unwrap_or(true),
            truth(&column, locale)?.unwrap_or(true),
        );
        let home = match home.foreign::<Thing>() {
            Some(Thing::Range(own)) => self.current(own)?.first().start,
            _ => Cell::default(),
        };
        let is_numbered = whole(&style)? == Some(-4150);
        let own = zone.ranges.iter().map(|own| match is_numbered {
            true => numbered(*own, is_fixed, home),
            false => fixed(*own, is_fixed.0, is_fixed.1),
        });
        let mut text = own.collect::<Vec<_>>().join(",");
        if truth(&external, locale)?.unwrap_or(false) {
            let place = format!("[{}]{}", self.name, self.sheet_name(zone.sheet));
            text = format!("'{}'!{text}", place.replace('\'', "''"));
        }
        Ok(Value::text(text))
    }

    fn offset(&self, zone: &Zone, given: &[Given]) -> Result<Zone, Fault> {
        let [rows, columns] = arranged(given, ["rowoffset", "columnoffset"])?;
        let gap = |value: &Value| present(value).map_or(Ok(0), |own| self.whole(own));
        let (rows, columns) = (gap(&rows)?, gap(&columns)?);
        let ranges = zone.ranges.iter().map(|own| {
            let start = moved(own.start, rows, columns)?;
            Some(Range::new(start, moved(own.end, rows, columns)?))
        });
        let ranges: Option<Vec<Range>> = ranges.collect();
        Ok(zone.with(ranges.ok_or_else(|| self.beyond())?, Unit::Cells))
    }

    fn resized(&self, zone: &Zone, given: &[Given]) -> Result<Zone, Fault> {
        let [rows, columns] = arranged(given, ["rowsize", "columnsize"])?;
        let own = zone.first();
        let size = |value: &Value, known: u32| match present(value) {
            Some(own) => self.whole(own),
            None => Ok(i64::from(known)),
        };
        let (rows, columns) = (size(&rows, own.rows())?, size(&columns, own.columns())?);
        if rows < 1 || columns < 1 {
            return Err(self.beyond());
        }
        let end = moved(own.start, rows - 1, columns - 1).ok_or_else(|| self.beyond())?;
        Ok(zone.with(vec![Range::new(own.start, end)], Unit::Cells))
    }

    fn merge(&mut self, zone: &Zone, is_across: bool) -> Result<(), Fault> {
        for range in &zone.ranges {
            let parts: Vec<Range> = match is_across {
                true => (range.start.row..=range.end.row)
                    .map(|row| {
                        Range::new(
                            Cell::new(row, range.start.column),
                            Cell::new(row, range.end.column),
                        )
                    })
                    .collect(),
                false => vec![*range],
            };
            for part in parts.into_iter().filter(|own| !own.is_single()) {
                // Excel при отключённых предупреждениях оставляет первую ячейку.
                let edit = self.book().merge(&chosen(zone, part), true);
                self.commit(edit)?;
            }
        }
        Ok(())
    }

    /// Вставляет или удаляет целые строки и столбцы.
    fn shift(&mut self, zone: &Zone, is_insertion: bool, given: &[Given]) -> Result<(), Fault> {
        let [_shift, _origin] = arranged(given, ["shift", "copyorigin"])?;
        // Снизу вверх: верхние правки не сдвинут остальные области.
        let mut ranges = zone.ranges.clone();
        ranges.sort_by_key(|own| std::cmp::Reverse((own.start.row, own.start.column)));
        if is_insertion && self.clip.is_some() {
            return self.insert_clip(zone);
        }
        for range in ranges {
            let at = self.address(zone.sheet, range);
            let edit = match (range.columns() == MAX_COLUMNS, range.rows() == MAX_ROWS) {
                (true, _) if is_insertion => Edit::InsertRows { at },
                (true, _) => Edit::DeleteRows { at },
                (_, true) if is_insertion => Edit::InsertColumns { at },
                (_, true) => Edit::DeleteColumns { at },
                _ => return Err(self.unsupported(PART)),
            };
            self.edit(&edit)?;
        }
        Ok(())
    }

    /// Строки или столбцы, которым подбирают размер.
    fn auto_fit(&mut self, zone: &Zone) -> Result<(), Fault> {
        data::fit(self, zone)
    }

    pub(super) fn set_range(
        &mut self,
        zone: &Zone,
        member: &str,
        value: Value,
    ) -> Result<(), Fault> {
        match member {
            // Присваивание объекта без `Set` берёт его значение.
            "" | "value" | "value2" | "formula" | "formula2" => {
                self.write(zone, &value, Language::English)
            }
            "formulalocal" | "formula2local" => self.write(zone, &value, self.language),
            "formular1c1" | "formular1c1local" | "formula2r1c1" => {
                self.write_numbered(zone, &value)
            }
            "formulaarray" => {
                // Движок сам считает массивы: формула ставится в первую ячейку.
                let first = self.zone(zone.sheet, Range::cell(zone.first().start));
                self.write(&first, &value, Language::English)
            }
            "mergecells" => match self.truth(&value)? {
                true => self.merge(zone, false),
                false => {
                    let edit = self.book().unmerge(&chosen(zone, zone.first()));
                    self.commit(edit)
                }
            },
            "name" => self.define(&self.text(&value)?, zone),
            "font" | "interior" | "borders"
                if matches!(value, Value::Object(Object::Foreign(_))) =>
            {
                Err(Fault::MEMBER.about(member))
            }
            _ => self.set_look(zone, member, &value),
        }
    }
}
