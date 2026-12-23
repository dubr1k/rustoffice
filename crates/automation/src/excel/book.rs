//! Книга и окно.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_commands::Edit;
use ro_i18n::Phrase;

use super::Excel;
use super::thing::Thing;
use crate::given::{arranged, given as present, needed, nothing, text};

const FILES: Phrase = Phrase::new(
    "макрос не открывает, не создаёт и не сохраняет файлы. Сохраните книгу сами после его работы",
    "a macro does not open, create or save files. Save the workbook yourself after it finishes",
);

impl Excel {
    pub(super) fn of_books(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(1)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let is_own = match needed(present(&index))? {
                    Value::Text(own) => own.to_lowercase() == self.name.to_lowercase(),
                    own => own.whole()? == 1,
                };
                match is_own {
                    true => Ok(Thing::Book.value()),
                    false => Err(Fault::SUBSCRIPT),
                }
            }
            "add" | "open" | "opentext" | "close" => Err(self.unsupported(FILES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_book(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "" | "name" | "fullname" => Ok(Value::from(self.name.as_str())),
            // Где лежит файл, макросу знать не нужно.
            "path" => Ok(Value::from("")),
            "application" | "parent" => Ok(Thing::Application.value()),
            "activesheet" => Ok(Thing::Sheet(self.active).value()),
            "sheets" | "worksheets" => match given.is_empty() {
                true => Ok(Thing::Sheets.value()),
                false => self.of_sheets("item", given),
            },
            "names" => match given.is_empty() {
                true => Ok(Thing::Names.value()),
                false => self.of_names("item", given),
            },
            "windows" => Ok(Thing::Window.value()),
            "saved" => Ok(Value::Boolean(!self.draft.is_changed())),
            "hasvbproject" => Ok(Value::Boolean(true)),
            "readonly" | "date1904" => Ok(Value::Boolean(
                member == "date1904" && self.book().book.settings.date_1904,
            )),
            "protectstructure" => Ok(Value::Boolean(self.book().protection.is_some())),
            "codename" => Ok(Value::from("ThisWorkbook")),
            "activate" => {
                nothing(given)?;
                Ok(Value::Empty)
            }
            "protect" => {
                let [password, ..] = arranged(given, ["password", "structure", "windows"])?;
                self.edit(&Edit::ProtectStructure {
                    password: text(&password, self.locale())?,
                })?;
                Ok(Value::Empty)
            }
            "unprotect" => {
                let [password] = arranged(given, ["password"])?;
                if self.book().protection.is_some() {
                    self.edit(&Edit::UnprotectStructure {
                        password: text(&password, self.locale())?,
                    })?;
                }
                Ok(Value::Empty)
            }
            // Сводные пересчитываются из ячеек, запросы в сеть не уходят.
            "refreshall" => {
                nothing(given)?;
                let has_pivots = self.book().layouts.iter().any(|own| !own.pivots.is_empty());
                if has_pivots {
                    self.edit(&Edit::RefreshPivots { at: None })?;
                }
                Ok(Value::Empty)
            }
            "save"
            | "saveas"
            | "savecopyas"
            | "close"
            | "exportasfixedformat"
            | "printout"
            | "printpreview"
            | "sendmail"
            | "followhyperlink" => Err(self.unsupported(FILES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_book(&mut self, member: &str, _: Value) -> Result<(), Fault> {
        match member {
            // Признак сохранения принадлежит окну: молча сбросить его нельзя.
            "saved" | "checkcompatibility" | "updatelinks" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_window(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let layout = self.book().layout(self.active).ok_or(Fault::OBJECT)?;
        match member {
            "" | "item" => Ok(Thing::Window.value()),
            "activate" => Ok(Value::Boolean(true)),
            "count" => Ok(Value::Long(1)),
            "displaygridlines" => Ok(Value::Boolean(layout.show_grid)),
            "freezepanes" => Ok(Value::Boolean(layout.frozen != ro_calc::Cell::default())),
            "splitrow" => Ok(Value::count(layout.frozen.row as usize)),
            "splitcolumn" => Ok(Value::count(layout.frozen.column as usize)),
            "zoom" => Ok(self.switches.get("zoom").unwrap_or(Value::Long(100))),
            "scrollrow" | "scrollcolumn" => Ok(self.switches.get(member).unwrap_or(Value::Long(1))),
            "activesheet" | "activecell" | "selection" | "rangeselection" => {
                nothing(given)?;
                let member = if member == "rangeselection" {
                    "selection"
                } else {
                    member
                };
                self.of_application(member, given)
            }
            "smallscroll" | "largescroll" | "scrollintoview" => Ok(Value::Empty),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_window(&mut self, member: &str, value: Value) -> Result<(), Fault> {
        let sheet = self.active;
        match member {
            "freezepanes" => {
                let at = match self.truth(&value)? {
                    false => ro_calc::Cell::default(),
                    true => {
                        let frozen = self.book().layout(sheet).map(|own| own.frozen);
                        // Уже заданное деление закрепляется как есть.
                        match frozen.filter(|own| *own != ro_calc::Cell::default()) {
                            Some(own) => own,
                            None => self.selected()?.first().start,
                        }
                    }
                };
                let edit = self.book().freeze(sheet, at);
                self.commit(edit)
            }
            "splitrow" | "splitcolumn" => {
                let count = u32::try_from(self.whole(&value)?).map_err(|_| Fault::ARGUMENT)?;
                let mut at = self
                    .book()
                    .layout(sheet)
                    .map_or_else(Default::default, |own| own.frozen);
                match member {
                    "splitrow" => at.row = count,
                    _ => at.column = count,
                }
                let edit = self.book().freeze(sheet, at);
                self.commit(edit)
            }
            // Масштаб и прокрутка в файл не входят и вид окна не меняют.
            "zoom" | "scrollrow" | "scrollcolumn" | "displaygridlines" | "windowstate" | "view"
            | "displayheadings" | "displayzeros" => {
                self.switches.set(member, value);
                Ok(())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}
