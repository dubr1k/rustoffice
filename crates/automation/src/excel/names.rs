//! Имена книги.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::SheetId;
use ro_commands::Edit;
use ro_i18n::Language;

use super::Excel;
use super::address::fixed;
use super::thing::{Thing, Zone};
use crate::given::{arranged, given as present, needed, nothing, place};

/// Служебные имена печати и отбора макросу не показываются.
fn is_service(name: &str) -> bool {
    name.to_lowercase().starts_with("_xlnm")
}

impl Excel {
    /// Имена книги, до которых можно дотянуться без указания листа.
    fn known(&self) -> Vec<String> {
        let own = self.book().book.names().iter();
        let own = own.filter(|own| own.scope.is_none() && !is_service(&own.name));
        own.map(|own| own.name.clone()).collect()
    }

    /// Формула имени без знака равенства.
    fn meaning(&self, name: &str) -> Result<String, Fault> {
        let mut own = self.book().book.names().iter();
        let own = own.find(|own| own.scope.is_none() && own.name == name);
        own.map(|own| own.source.clone()).ok_or(Fault::OBJECT)
    }

    fn name_like(&self, text: &str) -> Option<String> {
        // Перед именем может стоять имя книги или листа.
        let text = text.rsplit('!').next().unwrap_or(text).to_lowercase();
        self.known()
            .into_iter()
            .find(|own| own.to_lowercase() == text)
    }

    pub(super) fn of_names(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.known().len())),
            "" | "item" => {
                let names = ["index", "indexlocal", "refersto"];
                let [index, local, _] = arranged(given, names)?;
                let index = needed(present(&index).or(present(&local)))?;
                let known = self.known();
                let name = match self.plain(index)? {
                    Value::Text(own) => self.name_like(&own).ok_or(Fault::SUBSCRIPT)?,
                    own => known[place(&own, known.len())?].clone(),
                };
                Ok(Thing::Name(name).value())
            }
            "add" => {
                const NAMES: [&str; 11] = [
                    "name",
                    "refersto",
                    "visible",
                    "macrotype",
                    "shortcutkey",
                    "category",
                    "namelocal",
                    "referstolocal",
                    "categorylocal",
                    "referstor1c1",
                    "referstor1c1local",
                ];
                let own = arranged(given, NAMES)?;
                let name = needed(present(&own[0]).or(present(&own[6])))?;
                let name = self.text(name)?;
                let name = name.rsplit('!').next().unwrap_or(&name).to_owned();
                match (present(&own[1]), present(&own[7]), present(&own[9])) {
                    (Some(own), ..) => match own.foreign::<Thing>() {
                        Some(Thing::Range(zone)) => {
                            let zone = self.current(zone)?;
                            self.define(&name, &zone)?;
                        }
                        _ => {
                            let text = self.text(own)?;
                            self.explain(&name, &text, Language::English)?;
                        }
                    },
                    (None, Some(own), _) => {
                        let text = self.text(own)?;
                        self.explain(&name, &text, self.language)?;
                    }
                    (None, None, Some(own)) => {
                        let text = self.numbered_formula(&self.text(own)?, Default::default())?;
                        self.explain(&name, &text, Language::English)?;
                    }
                    _ => return Err(Fault::OPTIONAL),
                }
                let name = self.name_like(&name).ok_or(Fault::OBJECT)?;
                Ok(Thing::Name(name).value())
            }
            "application" => Ok(Thing::Application.value()),
            "parent" => Ok(Thing::Book.value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_name(
        &mut self,
        name: &str,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let source = self.meaning(name)?;
        match member {
            "name" | "namelocal" => Ok(Value::from(name)),
            "" | "refersto" | "value" => Ok(Value::text(format!("={source}"))),
            "referstorange" => {
                let zone = self.named(name, self.active)?;
                Ok(Thing::Range(zone).value())
            }
            "visible" => Ok(Value::Boolean(true)),
            "delete" => {
                self.explain(name, "", Language::English)?;
                Ok(Value::Empty)
            }
            "parent" => Ok(Thing::Book.value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_name(
        &mut self,
        name: &str,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "" | "refersto" | "value" => match value.foreign::<Thing>() {
                Some(Thing::Range(zone)) => {
                    let zone = self.current(zone)?;
                    self.define(name, &zone)
                }
                _ => {
                    let text = self.text(value)?;
                    self.explain(name, &text, Language::English)
                }
            },
            "visible" | "comment" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Задаёт или, если текст пуст, удаляет имя.
    fn explain(&mut self, name: &str, text: &str, language: Language) -> Result<(), Fault> {
        let edit = self.book().set_name(name, text, language);
        self.commit(edit)
    }

    fn fixed_address(&self, sheet: SheetId, zone: &Zone) -> String {
        let name = ro_calc::syntax::quote_sheet(self.sheet_name(sheet)).to_string();
        let own = zone.ranges.iter();
        let own = own.map(|own| format!("{name}!{}", fixed(*own, true, true)));
        own.collect::<Vec<_>>().join(",")
    }

    /// `Range.Name = "Итоги"`.
    pub(super) fn define(&mut self, name: &str, zone: &Zone) -> Result<(), Fault> {
        let text = self.fixed_address(zone.sheet, zone);
        self.edit(&Edit::SetName {
            name: name.to_owned(),
            formula: format!("={text}"),
        })
    }

    /// Имя, которое указывает ровно на этот диапазон.
    pub(super) fn name_of(&self, zone: &Zone) -> Result<Value, Fault> {
        let wanted = self.fixed_address(zone.sheet, zone);
        let own = self.known().into_iter();
        let mut own = own.filter(|name| self.meaning(name).is_ok_and(|own| own == wanted));
        let name = own.next().ok_or(Fault::host(
            self.language
                .pick("у этого диапазона нет имени", "this range has no name"),
        ))?;
        Ok(Thing::Name(name).value())
    }
}
