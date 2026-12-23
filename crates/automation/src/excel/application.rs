//! Объект `Application` и имена, доступные без него.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range};
use ro_i18n::Phrase;

use super::Excel;
use super::thing::{Thing, Unit, Zone};
use crate::given::{arranged, given as present, needed};

const SYSTEM: Phrase = Phrase::new(
    "макрос не может управлять программой: запускать по времени, менять клавиши и закрывать окно",
    "a macro cannot control the program: run on a schedule, change keys or close the window",
);

/// Больше областей пересечение не собирает.
const MAX_AREAS: usize = 10_000;

/// Настройки, которые макрос меняет и возвращает. На документ они не влияют.
fn switch(member: &str) -> Option<Value> {
    Some(match member {
        "screenupdating"
        | "displayalerts"
        | "enableevents"
        | "displaystatusbar"
        | "displayformulabar"
        | "interactive"
        | "visible"
        | "asktoupdatelinks"
        | "enableanimations"
        | "enablecancelkey"
        | "copyobjectswithcells"
        | "printcommunication" => Value::Boolean(true),
        "statusbar" | "cutcopymode" | "displayfullscreen" | "iteration" => Value::Boolean(false),
        "calculation" => Value::Long(-4105),
        "calculationstate" => Value::Long(0),
        "cursor" | "windowstate" => Value::Long(-4143),
        "referencestyle" => Value::Long(1),
        "caption" => Value::from("RustOffice"),
        "sheetsinnewworkbook" => Value::Long(1),
        _ => return None,
    })
}

impl Excel {
    /// Весь лист как диапазон.
    pub(super) fn all_cells(&self, sheet: ro_calc::SheetId, unit: Unit) -> Zone {
        let end = Cell::new(MAX_ROWS - 1, MAX_COLUMNS - 1);
        let own = self.zone(sheet, Range::new(Cell::default(), end));
        own.by(unit)
    }

    pub(super) fn of_application(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let shown = |zone: Zone| Ok(Thing::Range(zone).value());
        match member {
            "application" | "parent" => Ok(Thing::Application.value()),
            "" | "name" => Ok(Value::from("Microsoft Excel")),
            "version" => Ok(Value::from("16.0")),
            "build" => Ok(Value::Long(0)),
            // Имя пользователя и сведения о компьютере макросу не сообщаются.
            "username" | "path" | "defaultfilepath" => Ok(Value::from("")),
            "operatingsystem" => Ok(Value::from("RustOffice")),
            "pathseparator" => Ok(Value::from("/")),
            "decimalseparator" => Ok(self.separator(3)),
            "thousandsseparator" => Ok(self.separator(4)),
            "international" => {
                let [index] = arranged(given, ["index"])?;
                Ok(self.separator(self.whole(needed(present(&index))?)?))
            }
            "activeworkbook" | "thisworkbook" => Ok(Thing::Book.value()),
            "workbooks" => match given.is_empty() {
                true => Ok(Thing::Books.value()),
                false => self.of_books("item", given),
            },
            "activewindow" | "windows" => Ok(Thing::Window.value()),
            "activesheet" => Ok(Thing::Sheet(self.active).value()),
            "activecell" => {
                let zone = self.selected()?;
                shown(self.zone(zone.sheet, Range::cell(zone.first().start)))
            }
            "selection" => shown(self.selected()?),
            "sheets" | "worksheets" | "names" => self.of_book(member, given),
            "range" | "cells" | "rows" | "columns" => self.of_sheet(self.active, member, given),
            "worksheetfunction" => Ok(Thing::Function.value()),
            "evaluate" => {
                let [text] = arranged(given, ["name"])?;
                let text = self.text(needed(present(&text))?)?;
                self.evaluate(&text, self.active)
            }
            "intersect" => self.intersected(given),
            "union" => self.united(given),
            "calculate" | "calculatefull" | "calculatefullrebuild" => {
                let edit = self.book().calculate(member != "calculate", None);
                self.commit(Ok(edit))?;
                Ok(Value::Empty)
            }
            "goto" => {
                let [place, _] = arranged(given, ["reference", "scroll"])?;
                let zone = match place.foreign::<Thing>() {
                    Some(Thing::Range(own)) => self.current(own)?,
                    _ => self.named(&self.text(needed(present(&place))?)?, self.active)?,
                };
                self.choose(zone);
                Ok(Value::Empty)
            }
            // Ожидание ничего не даёт: перерисовки во время макроса нет.
            "wait" => Ok(Value::Boolean(true)),
            "volatile" => Ok(Value::Empty),
            "centimeterstopoints" | "inchestopoints" => {
                let [own] = arranged(given, ["value"])?;
                let scale = if member == "inchestopoints" {
                    72.0
                } else {
                    72.0 / 2.54
                };
                Ok(Value::Double(self.number(needed(present(&own))?)? * scale))
            }
            "quit" | "ontime" | "onkey" | "sendkeys" | "onundo" | "onrepeat"
            | "getopenfilename" | "getsaveasfilename" | "filedialog" | "vbe" | "commandbars"
            | "addins" => Err(self.unsupported(SYSTEM)),
            _ => match switch(member) {
                Some(value) => Ok(self.switches.get(member).unwrap_or(value)),
                None => self.of_function(member, given, false),
            },
        }
    }

    pub(super) fn set_application(&mut self, member: &str, value: Value) -> Result<(), Fault> {
        if switch(member).is_none() {
            return Err(Fault::MEMBER.about(member));
        }
        let value = self.plain(&value)?;
        if member == "cutcopymode" {
            self.clip = None;
        }
        self.switches.set(member, value);
        Ok(())
    }

    /// Разделители чисел и списков для `International`.
    fn separator(&self, index: i64) -> Value {
        let own =
            |russian: &str, english: &str| Value::from(*self.language.pick(&russian, &english));
        match index {
            3 => own(",", "."),
            4 => own("\u{a0}", ","),
            5 => own(";", ","),
            1 | 2 => Value::Long(match self.language {
                ro_i18n::Language::Russian => 7,
                ro_i18n::Language::English => 1,
            }),
            _ => Value::Empty,
        }
    }

    fn zones(&self, given: &[Given]) -> Result<Vec<Zone>, Fault> {
        let own = given
            .iter()
            .filter(|own| !matches!(own.value, Value::Missing));
        let zones = own.map(|own| match own.value.foreign::<Thing>() {
            Some(Thing::Range(zone)) => self.current(zone),
            _ => Err(Fault::TYPE),
        });
        let zones = zones.collect::<Result<Vec<_>, _>>()?;
        match zones.is_empty() {
            true => Err(Fault::OPTIONAL),
            false => Ok(zones),
        }
    }

    fn intersected(&self, given: &[Given]) -> Result<Value, Fault> {
        let zones = self.zones(given)?;
        let (first, rest) = zones.split_first().ok_or(Fault::OPTIONAL)?;
        let mut ranges = first.ranges.clone();
        for zone in rest {
            if zone.sheet != first.sheet {
                return Err(self.beyond());
            }
            let mut common = Vec::new();
            for one in &ranges {
                common.extend(zone.ranges.iter().filter_map(|two| one.intersection(two)));
                if common.len() > MAX_AREAS {
                    return Err(Fault::MEMORY);
                }
            }
            ranges = common;
        }
        Ok(match ranges.is_empty() {
            true => Value::NOTHING,
            false => Thing::Range(first.with(ranges, Unit::Cells)).value(),
        })
    }

    fn united(&self, given: &[Given]) -> Result<Value, Fault> {
        let zones = self.zones(given)?;
        let first = zones.first().ok_or(Fault::OPTIONAL)?;
        let mut ranges: Vec<Range> = Vec::new();
        for zone in &zones {
            if zone.sheet != first.sheet {
                return Err(self.beyond());
            }
            for own in &zone.ranges {
                if ranges.contains(own) {
                    continue;
                }
                // Соседние строки и столбцы срастаются: код обычно собирает
                // объединение по одной ячейке.
                match ranges.last_mut() {
                    Some(last)
                        if last.start.column == own.start.column
                            && last.end.column == own.end.column
                            && last.end.row + 1 == own.start.row =>
                    {
                        last.end = own.end;
                    }
                    Some(last)
                        if last.start.row == own.start.row
                            && last.end.row == own.end.row
                            && last.end.column + 1 == own.start.column =>
                    {
                        last.end = own.end;
                    }
                    _ => ranges.push(*own),
                }
            }
        }
        Ok(Thing::Range(first.with(ranges, Unit::Cells)).value())
    }
}
