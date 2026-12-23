//! События книги и листов: снаружи и от правок самого макроса.

use std::rc::Rc;

use ro_basic::Event;
use ro_basic::value::{Foreign, Value};
use ro_calc::{Range, SheetId};
use ro_macros::Program;

use super::Excel;
use super::changes::occasions;
use super::thing::{Thing, Unit, Zone};
use crate::Occasion;

/// Что из сделанного макросом уже стало событиями.
#[derive(Debug, Clone, Copy)]
pub(super) struct Seen {
    pub operations: usize,
    pub age: usize,
    pub sheet: SheetId,
    pub picks: usize,
}

impl Excel {
    /// Обработчики вызываются в порядке Excel: лист, книга, программа.
    pub(super) fn events(&self, occasion: &Occasion) -> Vec<Event> {
        let names = occasion.names(Program::Excel);
        let sheet = occasion.sheet();
        // Удалённому листу отвечать уже нечем.
        if sheet.is_some_and(|own| self.book().layout(own).is_none()) {
            return Vec::new();
        }
        let zone = |sheet: SheetId, ranges: &[Range]| {
            let own = Zone {
                sheet,
                ranges: ranges.to_vec(),
                unit: Unit::Cells,
                age: self.book().structure().len(),
            };
            Thing::Range(own).value()
        };
        let mut given = match occasion {
            Occasion::Save { is_elsewhere } => vec![Value::Boolean(*is_elsewhere)],
            Occasion::Changed(sheet, ranges) | Occasion::Selected(sheet, ranges) => {
                vec![zone(*sheet, ranges)]
            }
            Occasion::DoubleClicked(sheet, cell) => vec![zone(*sheet, &[Range::cell(*cell)])],
            _ => Vec::new(),
        };
        if occasion.has_cancel() {
            given.push(Value::Boolean(false));
        }
        let event = |thing: Thing, prefix: &str, name, given| {
            let owner: Rc<dyn Foreign> = Rc::new(thing);
            Event {
                source: Rc::clone(&owner),
                owner,
                prefix: prefix.to_owned(),
                name,
                given,
            }
        };
        let mut output = Vec::new();
        if let Some(sheet) = sheet {
            if !names.sheet.is_empty() {
                let own = event(Thing::Sheet(sheet), "worksheet", names.sheet, given.clone());
                output.push(own);
            }
            given.insert(0, Thing::Sheet(sheet).value());
            output.push(event(Thing::Book, "workbook", names.own, given.clone()));
            output.push(event(Thing::Application, "application", names.own, given));
        } else {
            output.push(event(Thing::Book, "workbook", names.own, given));
        }
        output
    }

    /// Превращает новые правки макроса в события. `EnableEvents = False`
    /// отменяет их, а не откладывает.
    pub(super) fn observe(&mut self) {
        let done = self.draft.operations();
        let now = Seen {
            operations: done.len(),
            age: self.book().structure().len(),
            sheet: self.active,
            picks: self.picks,
        };
        let seen = std::mem::replace(&mut self.seen, now);
        let is_quiet =
            now.operations == seen.operations && now.sheet == seen.sheet && now.picks == seen.picks;
        if is_quiet || self.heard.is_empty() || !self.answers_events() {
            return;
        }
        let fresh = self.draft.operations().get(seen.operations..);
        let mut all = occasions(fresh.unwrap_or_default().iter(), self.book(), seen.age);
        if now.sheet != seen.sheet {
            all.push(Occasion::Left(seen.sheet));
            all.push(Occasion::Entered(now.sheet));
        }
        if now.picks != seen.picks
            && let Ok(zone) = self.selected()
        {
            all.push(Occasion::Selected(zone.sheet, zone.ranges));
        }
        for occasion in all {
            let names = occasion.names(Program::Excel);
            if self.heard.contains(names.own) || self.heard.contains(names.sheet) {
                let events = self.events(&occasion);
                self.news.extend(events);
            }
        }
    }

    fn answers_events(&self) -> bool {
        let own = self.switches.get("enableevents");
        own.is_none_or(|own| own.truth(self.locale()).unwrap_or(true))
    }
}
