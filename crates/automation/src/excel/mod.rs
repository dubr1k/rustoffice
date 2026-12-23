//! Объектная модель Excel.

mod address;
mod application;
mod book;
mod cells;
mod changes;
mod chart;
mod condition;
mod data;
mod events;
mod function;
mod look;
mod names;
mod notes;
mod page;
mod paste;
mod range;
mod sheet;
mod table;
mod thing;
mod validation;

pub(crate) use address::short;
pub(crate) use cells::error_number;
pub(crate) use changes::{areas, occasions};
pub(crate) use look::{letters, line_style};
pub(crate) use sheet::modules;

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use ro_basic::value::{Foreign, Value};
use ro_basic::{Event, Fault, Given, Locale};
use ro_calc::{Range, SheetId};
use ro_commands::{Draft, Edit, Plan};
use ro_i18n::{Language, Phrase};
use ro_macros::Project;
use ro_sheets::{EditError, Selection, SheetsTransaction, StructureChange, Workbook};

use crate::Occasion;
use crate::occasion::endings;
use crate::suite::{Suite, Switches, refused};
use thing::{Thing, Unit, Zone};

/// Объект, который указывал на удалённые ячейки.
const GONE: Phrase = Phrase::new(
    "ячейки, на которые указывал объект, удалены",
    "the cells this object pointed to are gone",
);

pub(crate) struct Excel {
    draft: Draft<Workbook>,
    name: String,
    language: Language,
    active: SheetId,
    /// Что выделено на листах, где макрос что-то выделял.
    chosen: HashMap<SheetId, Zone>,
    clip: Option<paste::Clip>,
    sought: Option<data::Search>,
    switches: Switches,
    /// Имена модулей листов.
    modules: Vec<(String, SheetId)>,
    /// Прежние и новые имена таблиц: объекты помнят прежние.
    renamed: Vec<(String, String)>,
    blanks: Vec<chart::Blank>,
    /// Сколько раз выделение менялось.
    picks: usize,
    /// События, на которые код ещё не ответил.
    news: VecDeque<Event>,
    seen: events::Seen,
    /// Какие события код слушает.
    heard: HashSet<String>,
}

impl Excel {
    pub fn new(
        mut draft: Draft<Workbook>,
        project: &Project,
        name: String,
        language: Language,
        now: f64,
    ) -> Self {
        draft.brief(|book| book.book.environment.now = now);
        let start = *draft.selection();
        let modules = sheet::modules(draft.model(), project);
        let mut own = Self {
            active: start.sheet,
            draft,
            name,
            language,
            chosen: HashMap::new(),
            clip: None,
            sought: None,
            switches: Switches::default(),
            modules,
            renamed: Vec::new(),
            blanks: Vec::new(),
            picks: 0,
            news: VecDeque::new(),
            seen: events::Seen {
                operations: 0,
                age: 0,
                sheet: start.sheet,
                picks: 0,
            },
            heard: endings(project),
        };
        if own.book().layout(own.active).is_none() {
            own.active = own.book().first_sheet().unwrap_or_default();
        }
        let zone = own.zone(own.active, start.range());
        own.chosen.insert(own.active, zone);
        own.seen.sheet = own.active;
        own.seen.age = own.book().structure().len();
        own
    }

    fn book(&self) -> &Workbook {
        self.draft.model()
    }

    fn locale(&self) -> Locale {
        Locale {
            language: self.language,
        }
    }

    fn text(&self, value: &Value) -> Result<String, Fault> {
        let value = self.plain(value)?;
        Ok(value.to_text(self.locale())?.to_string())
    }

    fn truth(&self, value: &Value) -> Result<bool, Fault> {
        self.plain(value)?.truth(self.locale())
    }

    fn number(&self, value: &Value) -> Result<f64, Fault> {
        self.plain(value)?.number_in(self.locale())
    }

    fn whole(&self, value: &Value) -> Result<i64, Fault> {
        self.plain(value)?.whole()
    }

    fn unsupported(&self, text: Phrase) -> Fault {
        crate::suite::unsupported(text, self.language)
    }

    /// Правка общей операцией.
    fn edit(&mut self, edit: &Edit) -> Result<(), Fault> {
        let done = self.draft.edit(edit);
        done.map(|_| ())
            .map_err(|error| refused(&error, self.language))
    }

    /// Правка редактора, у которой нет адресной операции.
    fn commit(&mut self, edit: Result<SheetsTransaction, EditError>) -> Result<(), Fault> {
        let edit = edit.map_err(|error| {
            let error = ro_commands::CommandError::invalid(&error);
            refused(&error, self.language)
        })?;
        let done = self.draft.commit(edit);
        done.map_err(|error| refused(&error, self.language))
    }

    fn zone(&self, sheet: SheetId, range: Range) -> Zone {
        Zone {
            sheet,
            ranges: vec![range],
            unit: Unit::Cells,
            age: self.book().structure().len(),
        }
    }

    /// Диапазон с поправкой на строки и столбцы, вставленные и удалённые после
    /// создания объекта.
    fn current(&self, zone: &Zone) -> Result<Zone, Fault> {
        let gone = || Fault::host(GONE.get(self.language));
        self.book().layout(zone.sheet).ok_or_else(gone)?;
        let changes = self.book().structure();
        let mut ranges = zone.ranges.clone();
        for change in changes.get(zone.age..).unwrap_or_default() {
            if let StructureChange::Cells { sheet, edit, .. } = change
                && *sheet == zone.sheet
            {
                ranges = ranges
                    .into_iter()
                    .filter_map(|own| edit.range(own))
                    .collect();
            }
        }
        if ranges.is_empty() {
            return Err(gone());
        }
        Ok(Zone {
            ranges,
            age: changes.len(),
            ..zone.clone()
        })
    }

    fn sheet_name(&self, sheet: SheetId) -> &str {
        let own = self.book().book.sheet(sheet);
        own.map_or("", |own| own.name.as_str())
    }

    /// Выделение на активном листе.
    fn selected(&self) -> Result<Zone, Fault> {
        match self.chosen.get(&self.active) {
            Some(zone) => self.current(zone),
            None => Ok(self.zone(self.active, Range::cell(ro_calc::Cell::default()))),
        }
    }

    fn choose(&mut self, zone: Zone) {
        self.active = zone.sheet;
        let known = self.selected();
        self.picks += usize::from(known.is_ok_and(|own| own != zone));
        self.chosen.insert(zone.sheet, zone);
    }

    /// Свойства и методы объекта.
    fn member(&mut self, thing: &Thing, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match thing {
            Thing::Application => self.of_application(member, given),
            Thing::Function => self.of_function(member, given, true),
            Thing::Books => self.of_books(member, given),
            Thing::Book => self.of_book(member, given),
            Thing::Window => self.of_window(member, given),
            Thing::Sheets => self.of_sheets(member, given),
            Thing::Sheet(sheet) => self.of_sheet(*sheet, member, given),
            Thing::Range(zone) => {
                let zone = self.current(zone)?;
                self.of_range(&zone, member, given)
            }
            Thing::Areas(zone) => {
                let zone = self.current(zone)?;
                self.of_areas(&zone, member, given)
            }
            Thing::Font(zone) => {
                let zone = self.current(zone)?;
                self.of_font(&zone, member, given)
            }
            Thing::Interior(zone) => {
                let zone = self.current(zone)?;
                self.of_interior(&zone, member, given)
            }
            Thing::Borders(zone, edge) => {
                let zone = self.current(zone)?;
                self.of_borders(&zone, *edge, member, given)
            }
            Thing::Validation(zone) => {
                let zone = self.current(zone)?;
                self.of_validation(&zone, member, given)
            }
            Thing::Conditions(zone) => {
                let zone = self.current(zone)?;
                self.of_conditions(&zone, member, given)
            }
            Thing::Condition(sheet, rule) => self.of_condition(*sheet, *rule, member, given),
            Thing::ConditionLook(sheet, rule, is_fill) => {
                self.of_condition_look(*sheet, *rule, *is_fill, member)
            }
            Thing::Links(zone) => {
                let zone = self.current(zone)?;
                self.of_links(&zone, member, given)
            }
            Thing::Link(key) => self.of_link(*key, member, given),
            Thing::Names => self.of_names(member, given),
            Thing::Name(name) => self.of_name(name, member, given),
            Thing::Comments(sheet) => self.of_comments(*sheet, member, given),
            Thing::Comment(key) => self.of_comment(*key, member, given),
            Thing::Tables(sheet) => self.of_tables(*sheet, member, given),
            Thing::Table(name) => self.of_table(name, member, given),
            Thing::TableRows(name) => self.of_table_rows(name, member, given),
            Thing::TableRow(name, row) => self.of_table_row(name, *row, member, given),
            Thing::TableColumns(name) => self.of_table_columns(name, member, given),
            Thing::TableColumn(name, column) => self.of_table_column(name, *column, member, given),
            Thing::Page(sheet) => self.of_page(*sheet, member, given),
            Thing::Shapes(sheet) => self.of_shapes(*sheet, member, given),
            Thing::Charts(sheet) => self.of_charts(*sheet, member, given),
            Thing::Holder(sheet, chart) => self.of_holder((*sheet, *chart), member, given),
            Thing::Chart(sheet, chart) => self.of_chart((*sheet, *chart), member, given),
            Thing::ChartTitle(sheet, chart) => self.of_title((*sheet, *chart), member),
            Thing::Legend(sheet, chart) => self.of_legend((*sheet, *chart), member),
            Thing::Axis(sheet, chart, is_across) => {
                self.of_axis((*sheet, *chart), *is_across, member)
            }
            Thing::SeriesList(sheet, chart) => self.of_series_list((*sheet, *chart), member, given),
            Thing::Series(sheet, chart, index) => self.of_series((*sheet, *chart), *index, member),
            Thing::Filter(sheet) => self.of_filter(*sheet, member, given),
        }
    }

    fn change(
        &mut self,
        thing: &Thing,
        member: &str,
        given: &[Given],
        value: Value,
    ) -> Result<(), Fault> {
        // Свойство с аргументами и без записи — это объект, значение которого
        // меняют: `Cells(1, 2) = 5`.
        let through = |own: Result<Value, Fault>| match own? {
            Value::Object(ro_basic::value::Object::Foreign(own)) => Ok(own),
            _ => Err(Fault::COUNT.about(member)),
        };
        match thing {
            Thing::Application => self.set_application(member, value),
            Thing::Book => self.set_book(member, value),
            Thing::Window => self.set_window(member, value),
            Thing::Sheet(sheet) => match member {
                "range" | "cells" | "rows" | "columns" => {
                    let own = through(self.of_sheet(*sheet, member, given))?;
                    Suite::set(self, &own, "", &[], value)
                }
                _ => self.set_sheet(*sheet, member, value),
            },
            Thing::Range(zone) => {
                let zone = self.current(zone)?;
                match member {
                    "range" | "cells" | "rows" | "columns" | "item" | "offset" | "resize" => {
                        let own = through(self.of_range(&zone, member, given))?;
                        Suite::set(self, &own, "", &[], value)
                    }
                    "" if !given.is_empty() => {
                        let own = through(self.of_range(&zone, "item", given))?;
                        Suite::set(self, &own, "", &[], value)
                    }
                    _ => self.set_range(&zone, member, value),
                }
            }
            Thing::Font(zone) => {
                let zone = self.current(zone)?;
                self.set_font(&zone, member, &value)
            }
            Thing::Interior(zone) => {
                let zone = self.current(zone)?;
                self.set_interior(&zone, member, &value)
            }
            Thing::Borders(zone, edge) => {
                let zone = self.current(zone)?;
                self.set_border(&zone, *edge, member, &value)
            }
            Thing::Validation(zone) => {
                let zone = self.current(zone)?;
                self.set_validation(&zone, member, &value)
            }
            Thing::Condition(sheet, rule) => self.set_condition(*sheet, *rule, member, &value),
            Thing::ConditionLook(sheet, rule, is_fill) => {
                self.set_condition_look((*sheet, *rule), *is_fill, member, &value)
            }
            Thing::Name(name) => self.set_name(name, member, &value),
            Thing::Table(name) => self.set_table(name, member, &value),
            Thing::TableColumn(name, column) => {
                self.set_table_column(name, *column, member, &value)
            }
            Thing::Page(sheet) => self.set_page(*sheet, member, &value),
            Thing::Holder(sheet, chart) => self.set_holder((*sheet, *chart), member, &value),
            Thing::Chart(sheet, chart) => self.set_chart((*sheet, *chart), member, &value),
            Thing::ChartTitle(sheet, chart) => self.set_title((*sheet, *chart), member, &value),
            Thing::Legend(sheet, chart) => self.set_legend((*sheet, *chart), member, &value),
            Thing::Axis(sheet, chart, is_across) => {
                self.set_axis((*sheet, *chart), *is_across, member, &value)
            }
            Thing::Series(sheet, chart, index) => {
                self.set_series((*sheet, *chart), *index, member, &value)
            }
            Thing::Link(key) => self.set_link(*key, member, &value),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn list(&mut self, thing: &Thing) -> Result<Vec<Value>, Fault> {
        match thing {
            Thing::Range(zone) => {
                let zone = self.current(zone)?;
                self.parts(&zone)
            }
            Thing::Areas(zone) => {
                let zone = self.current(zone)?;
                let own = zone.ranges.iter();
                Ok(own
                    .map(|own| Thing::Range(zone.with(vec![*own], Unit::Cells)).value())
                    .collect())
            }
            Thing::Borders(zone, thing::Edge::All) => {
                let edges = [
                    thing::Edge::Left,
                    thing::Edge::Right,
                    thing::Edge::Top,
                    thing::Edge::Bottom,
                    thing::Edge::Vertical,
                    thing::Edge::Horizontal,
                ];
                let own = edges.into_iter();
                Ok(own
                    .map(|edge| Thing::Borders(zone.clone(), edge).value())
                    .collect())
            }
            // У остальных собраний элементы идут по номерам.
            Thing::Books
            | Thing::Sheets
            | Thing::Names
            | Thing::Links(_)
            | Thing::Conditions(_)
            | Thing::Comments(_)
            | Thing::Tables(_)
            | Thing::TableRows(_)
            | Thing::TableColumns(_)
            | Thing::Shapes(_)
            | Thing::SeriesList(..)
            | Thing::Charts(_) => {
                let count = self.member(thing, "count", &[])?.whole()?;
                let items = (1..=count).map(|index| {
                    let index = Given {
                        name: None,
                        value: Value::whole_number(index),
                    };
                    self.member(thing, "item", &[index])
                });
                items.collect()
            }
            _ => Err(Fault::MEMBER),
        }
    }
}

fn thing(object: &Rc<dyn Foreign>) -> Result<&Thing, Fault> {
    let own: &dyn std::any::Any = &**object;
    own.downcast_ref().ok_or(Fault::TYPE)
}

impl Suite for Excel {
    fn global(&mut self, name: &str, given: &[Given]) -> Result<Option<Value>, Fault> {
        if name == "application" {
            return Ok(Some(Thing::Application.value()));
        }
        // Имя модуля листа — сам лист, даже если код в модуле не писали.
        if let Some(own) = self.module(name)
            && given.is_empty()
        {
            return Ok(Some(own));
        }
        match self.of_application(name, given) {
            Ok(value) => Ok(Some(value)),
            Err(fault) if fault.number == Fault::MEMBER.number => Ok(None),
            Err(fault) => Err(fault),
        }
    }

    fn module(&mut self, name: &str) -> Option<Value> {
        let name = name.to_lowercase();
        let mut own = self.modules.iter();
        if let Some((_, sheet)) = own.find(|(known, _)| *known == name) {
            return Some(Thing::Sheet(*sheet).value());
        }
        matches!(name.as_str(), "thisworkbook" | "этакнига").then(|| Thing::Book.value())
    }

    fn call(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        self.member(thing(object)?, member, given)
    }

    fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        value: Value,
    ) -> Result<(), Fault> {
        self.change(thing(object)?, member, given, value)
    }

    fn items(&mut self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        self.list(thing(object)?)
    }

    fn bracket(&mut self, text: &str) -> Result<Value, Fault> {
        self.evaluate(text, self.active)
    }

    fn occasion(&mut self, occasion: &Occasion) -> Vec<Event> {
        self.events(occasion)
    }

    fn news(&mut self) -> Option<Event> {
        if self.news.is_empty() {
            self.observe();
        }
        self.news.pop_front()
    }

    fn finish(mut self: Box<Self>, label: Phrase) -> Option<Plan> {
        let zone = self.selected().ok();
        let range = zone.map_or(Range::cell(ro_calc::Cell::default()), |own| own.first());
        let chosen = Selection {
            sheet: self.active,
            active: range.start,
            anchor: range.end,
        };
        if !self.draft.is_changed() && *self.draft.selection() == chosen {
            return None;
        }
        self.draft.select(chosen);
        Some(self.draft.into_plan(label))
    }
}
