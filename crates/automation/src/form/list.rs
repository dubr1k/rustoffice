//! Списки: строки, столбцы, выбранное и связь с ячейками.

use std::rc::Rc;

use ro_basic::value::{Array, Object, Value};
use ro_basic::{Fault, Given, Locale};
use ro_macros::ControlKind;

use super::Forms;
use super::pane::{Item, MAX_ROWS};
use crate::given::{arranged, given as known, needed, nothing, whole};
use crate::suite::Suite;

/// Больше столбцов у списка Office не бывает.
const MAX_COLUMNS: usize = 256;

/// Строки из массива, диапазона или одного значения.
fn rows(value: &Value, locale: Locale) -> Result<Vec<Vec<String>>, Fault> {
    let text = |own: &Value| match own {
        Value::Null | Value::Error(_) => Ok(String::new()),
        own => Ok::<_, Fault>(own.to_text(locale)?.to_string()),
    };
    let Value::Array(own) = value else {
        return Ok(vec![vec![text(value)?]]);
    };
    match *own.bounds() {
        [(first, last)] => {
            check(last - first)?;
            let rows = (first..=last).map(|row| Ok(vec![text(own.get(&[row])?)?]));
            rows.collect()
        }
        [(first, last), (left, right)] => {
            check(last - first)?;
            let right = right.min(left + MAX_COLUMNS as i32 - 1);
            let rows = (first..=last).map(|row| {
                let cells = (left..=right).map(|column| text(own.get(&[row, column])?));
                cells.collect()
            });
            rows.collect()
        }
        _ => Err(Fault::TYPE),
    }
}

fn check(count: i32) -> Result<(), Fault> {
    match usize::try_from(count).is_ok_and(|own| own >= MAX_ROWS) {
        true => Err(Fault::MEMORY),
        false => Ok(()),
    }
}

/// `"50;0;30 pt"` — ширина в пунктах, пустая часть — на усмотрение программы.
fn widths(text: &str) -> Result<Vec<Option<f64>>, Fault> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let own = text.split(';').map(|own| {
        let own = own.trim().to_lowercase().replace(',', ".");
        // Число без единиц — пункты.
        let (number, unit) = match own.find(|own: char| own.is_alphabetic()) {
            Some(at) => own.split_at(at),
            None => (own.as_str(), "pt"),
        };
        if number.trim().is_empty() {
            return Ok(None);
        }
        let own: f64 = number.trim().parse().map_err(|_| Fault::ARGUMENT)?;
        let size = match unit.trim() {
            "in" | "дюйм" => 72.0,
            "cm" | "см" => 72.0 / 2.54,
            _ => 1.0,
        };
        Ok(Some(own * size).filter(|own| (0.0..=10_000.0).contains(own)))
    });
    own.take(MAX_COLUMNS).collect()
}

impl Item {
    /// Место строки по номеру с нуля.
    fn row(&self, value: &Value) -> Result<usize, Fault> {
        let own = whole(value)?.ok_or(Fault::OPTIONAL)?;
        let own = usize::try_from(own).ok();
        own.filter(|own| *own < self.rows.len())
            .ok_or(Fault::ARGUMENT)
    }

    /// После правки строк выбранные номера сдвигаются.
    fn shift(&mut self, at: usize, is_added: bool) {
        let own = self.chosen.iter().filter_map(|row| match row {
            row if *row < at => Some(*row),
            row if is_added => Some(row + 1),
            row if *row == at => None,
            row => Some(row - 1),
        });
        self.chosen = own.collect();
    }
}

fn column(value: &Value) -> Result<usize, Fault> {
    let own = whole(value)?.unwrap_or_default();
    let own = usize::try_from(own).ok();
    own.filter(|own| *own < MAX_COLUMNS).ok_or(Fault::ARGUMENT)
}

impl Forms {
    pub(super) fn of_list(
        &mut self,
        (pane, at): (usize, usize),
        member: &str,
        given: &[Given],
        _: &mut dyn Suite,
    ) -> Result<Value, Fault> {
        let locale = self.locale;
        let own = &mut self.panes[pane].items[at];
        Ok(match member {
            "listcount" => Value::count(own.rows.len()),
            "listindex" => match own.index() {
                Some(row) => Value::count(row),
                None => Value::Long(-1),
            },
            "columncount" => Value::Long(i32::from(own.control.columns)),
            "boundcolumn" => Value::Long(i32::from(own.control.bound)),
            "textcolumn" => Value::Long(-1),
            "columnwidths" => {
                let widths = own.control.widths.iter();
                let widths = widths.map(|own| match own {
                    Some(own) => format!("{own} pt"),
                    None => String::new(),
                });
                Value::text(widths.collect::<Vec<_>>().join(";"))
            }
            "multiselect" => Value::Long(i32::from(own.control.is_multiple)),
            "style" => Value::Long(if own.control.is_strict { 2 } else { 0 }),
            "matchfound" => Value::Boolean(!own.chosen.is_empty()),
            "selected" => {
                let [row] = arranged(given, ["pvargindex"])?;
                let row = own.row(&row)?;
                Value::Boolean(own.chosen.contains(&row))
            }
            "list" => {
                let [row, place] = arranged(given, ["pvargindex", "pvargcolumn"])?;
                match known(&row) {
                    Some(row) => {
                        let row = own.row(row)?;
                        Value::text(own.cell(row, column(&place)?).unwrap_or_default())
                    }
                    None => table(own),
                }
            }
            // Здесь сначала столбец, потом строка.
            "column" => {
                let [place, row] = arranged(given, ["pvargcolumn", "pvargindex"])?;
                let row = match known(&row) {
                    Some(row) => Some(own.row(row)?),
                    None => own.index(),
                };
                match row {
                    Some(row) => Value::text(own.cell(row, column(&place)?).unwrap_or_default()),
                    None => Value::Null,
                }
            }
            "additem" => {
                let [text, row] = arranged(given, ["pvargitem", "pvargindex"])?;
                let text = match known(&text) {
                    Some(own) => own.to_text(locale)?.to_string(),
                    None => String::new(),
                };
                if own.rows.len() >= MAX_ROWS {
                    return Err(Fault::MEMORY);
                }
                let row = match whole(&row)? {
                    Some(row) => {
                        let row = usize::try_from(row).ok();
                        needed(row.filter(|row| *row <= own.rows.len()))?
                    }
                    None => own.rows.len(),
                };
                own.rows.insert(row, vec![text]);
                own.shift(row, true);
                self.is_changed = true;
                Value::Empty
            }
            "removeitem" => {
                let [row] = arranged(given, ["pvargindex"])?;
                let row = own.row(&row)?;
                own.rows.remove(row);
                own.shift(row, false);
                self.is_changed = true;
                Value::Empty
            }
            "clear" => {
                nothing(given)?;
                own.rows.clear();
                own.choose(None);
                self.is_changed = true;
                Value::Empty
            }
            _ => self.switch(pane, Some(at), member)?,
        })
    }

    pub(super) fn set_list(
        &mut self,
        (pane, at): (usize, usize),
        member: &str,
        given: &[Given],
        value: &Value,
    ) -> Result<(), Fault> {
        let locale = self.locale;
        let own = &mut self.panes[pane].items[at];
        let small = || u16::try_from(value.whole()?).map_err(|_| Fault::ARGUMENT);
        match member {
            "listindex" => {
                let row = match value.whole()? {
                    -1 => None,
                    _ => Some(own.row(value)?),
                };
                if own.index() == row {
                    return Ok(());
                }
                own.choose(row);
                for name in ["change", "click"] {
                    let event = self.event(pane, Some(at), name, Vec::new());
                    self.notify(event);
                }
            }
            "selected" => {
                let [row] = arranged(given, ["pvargindex"])?;
                let row = own.row(&row)?;
                let is_on = value.truth(locale)?;
                if own.chosen.contains(&row) == is_on {
                    return Ok(());
                }
                if !own.control.is_multiple {
                    own.chosen.clear();
                }
                own.chosen.retain(|own| *own != row);
                if is_on {
                    let place = own.chosen.partition_point(|own| *own < row);
                    own.chosen.insert(place, row);
                }
                let event = self.event(pane, Some(at), "change", Vec::new());
                self.notify(event);
            }
            "list" | "column" => {
                let names = match member {
                    "list" => ["pvargindex", "pvargcolumn"],
                    _ => ["pvargcolumn", "pvargindex"],
                };
                let [mut row, mut place] = arranged(given, names)?;
                if member == "column" {
                    std::mem::swap(&mut row, &mut place);
                }
                if known(&row).is_none() && known(&place).is_none() {
                    let mut own = rows(value, locale)?;
                    if member == "column" {
                        own = turned(&own);
                    }
                    return self.refill(pane, at, own);
                }
                let (row, column) = (own.row(&row)?, column(&place)?);
                let text = value.to_text(locale)?.to_string();
                let cells = &mut own.rows[row];
                if cells.len() <= column {
                    cells.resize(column + 1, String::new());
                }
                cells[column] = text;
            }
            "columncount" => own.control.columns = small()?.min(MAX_COLUMNS as u16),
            "boundcolumn" => own.control.bound = small()?,
            "columnwidths" => own.control.widths = widths(&value.to_text(locale)?)?,
            "multiselect" => {
                own.control.is_multiple = value.whole()? != 0;
                own.chosen.truncate(1);
            }
            "style" => own.control.is_strict = value.whole()? == 2,
            "textcolumn" => {}
            _ => return self.turn(pane, Some(at), member, value),
        }
        Ok(())
    }

    fn refill(&mut self, pane: usize, at: usize, rows: Vec<Vec<String>>) -> Result<(), Fault> {
        let own = &mut self.panes[pane].items[at];
        own.rows = rows;
        // Набранное в поле остаётся, выбор — нет.
        own.chosen.clear();
        self.is_changed = true;
        Ok(())
    }

    /// Берёт строки и значение из связанных ячеек.
    pub(super) fn fill(
        &mut self,
        pane: usize,
        at: usize,
        suite: &mut dyn Suite,
    ) -> Result<(), Fault> {
        let control = &self.panes[pane].items[at].control;
        let (source, list) = (control.source.clone(), control.rows.clone());
        if !list.is_empty()
            && let Some(value) = linked(&list, suite)?
        {
            let rows = rows(&value, self.locale)?;
            self.refill(pane, at, rows)?;
        }
        if !source.is_empty()
            && let Some(value) = linked(&source, suite)?
        {
            let locale = self.locale;
            let own = &mut self.panes[pane].items[at];
            match own.control.kind {
                ControlKind::CheckBox | ControlKind::OptionButton | ControlKind::ToggleButton => {
                    let is_on = value.truth(locale).unwrap_or(false);
                    own.control.value = if is_on { "1" } else { "0" }.to_owned();
                }
                ControlKind::ScrollBar | ControlKind::SpinButton => {
                    own.control.position = value.long(locale).unwrap_or(own.control.position);
                }
                ControlKind::ListBox => {
                    let text = value.to_text(locale)?.to_string();
                    let column = usize::from(own.control.bound.max(1)) - 1;
                    let row = (0..own.rows.len()).find(|row| own.cell(*row, column) == Some(&text));
                    own.choose(row);
                }
                _ => own.write(value.to_text(locale)?.to_string()),
            }
        }
        Ok(())
    }

    /// Отдаёт значение связанной ячейке.
    pub(super) fn store(
        &mut self,
        pane: usize,
        at: usize,
        suite: &mut dyn Suite,
    ) -> Result<(), Fault> {
        let source = self.panes[pane].items[at].control.source.clone();
        if source.is_empty() {
            return Ok(());
        }
        let value = self.of_item((pane, at), "value", &[], suite)?;
        match suite.bracket(&source)? {
            Value::Object(Object::Foreign(own)) => suite.set(&own, "value", &[], value),
            _ => Err(Fault::ARGUMENT.about(source)),
        }
    }
}

/// Значения ячеек по адресу. В тексте и презентации ячеек нет.
fn linked(address: &str, suite: &mut dyn Suite) -> Result<Option<Value>, Fault> {
    match suite.bracket(address) {
        Ok(Value::Object(Object::Foreign(own))) => suite.call(&own, "value", &[]).map(Some),
        _ => Ok(None),
    }
}

/// Весь список массивом от нуля.
fn table(own: &Item) -> Value {
    if own.rows.is_empty() {
        return Value::Null;
    }
    let width = own.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let own = Array::grid(0, (own.rows.len(), width), |row, column| {
        Value::text(own.cell(row, column).unwrap_or_default())
    });
    Value::Array(Rc::new(own))
}

fn turned(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let width = rows.iter().map(Vec::len).max().unwrap_or_default();
    let cell = |row: &Vec<String>, at: usize| row.get(at).cloned().unwrap_or_default();
    (0..width)
        .map(|at| rows.iter().map(|row| cell(row, at)).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_read_like_in_office() {
        let own = widths("0 pt;72;1 in;").unwrap();
        assert_eq!(own, [Some(0.0), Some(72.0), Some(72.0), None]);
        assert!(widths("x").is_ok() && widths("1.2.3").is_err());
    }

    #[test]
    fn columns_become_rows() {
        let own = |own: &[&str]| own.iter().map(|own| (*own).to_owned()).collect::<Vec<_>>();
        let rows = turned(&[own(&["a", "b"]), own(&["c"])]);
        assert_eq!(rows, [own(&["a", "c"]), own(&["b", ""])]);
    }
}
