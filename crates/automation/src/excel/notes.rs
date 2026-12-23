//! Примечания и гиперссылки листа.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{CellKey, Range, SheetId};
use ro_commands::Edit;
use ro_i18n::Phrase;
use ro_sheets::{LinkTarget, SheetComment};

use super::Excel;
use super::cells::chosen;
use super::thing::{Thing, Zone};
use crate::given::{arranged, given as present, needed, nothing, place, text, truth};

const OPEN: Phrase = Phrase::new(
    "макрос не открывает ссылки, нажмите на неё сами",
    "a macro does not open links, click the link yourself",
);
const BUSY: Phrase = Phrase::new(
    "у ячейки уже есть примечание",
    "the cell already has a comment",
);

/// Адрес и место внутри книги, как их делит Excel.
fn halves(target: &LinkTarget) -> (&str, &str) {
    match target {
        LinkTarget::Address(own) | LinkTarget::Foreign(own) => {
            own.split_once('#').unwrap_or((own, ""))
        }
        LinkTarget::Place(own) => ("", own),
    }
}

fn joined(address: &str, place: &str) -> String {
    match place.is_empty() {
        true => address.to_owned(),
        false => format!("{address}#{place}"),
    }
}

impl Excel {
    pub(super) fn comment(&self, key: CellKey) -> Value {
        match self.book().comment_at(key).is_some() {
            true => Thing::Comment(key).value(),
            false => Value::NOTHING,
        }
    }

    fn comment_address(&self, key: CellKey) -> Result<String, Fault> {
        let own = self.book().comment_at(key).ok_or(Fault::OBJECT)?;
        Ok(format!("{}/{}", self.book().address(key), own.thread.id()))
    }

    pub(super) fn add_comment(&mut self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        let [text] = arranged(given, ["text"])?;
        let key = zone.key();
        if self.book().comment_at(key).is_some() {
            return Err(self.unsupported(BUSY));
        }
        let text = match present(&text) {
            Some(own) => self.text(own)?,
            None => String::new(),
        };
        self.edit(&Edit::AddComment {
            at: self.address(key.sheet, Range::cell(key.cell)),
            find: None,
            text,
            author: None,
        })?;
        Ok(Thing::Comment(key).value())
    }

    pub(super) fn clear_comments(&mut self, zone: &Zone) -> Result<(), Fault> {
        let own = self.book().comments(zone.sheet).iter();
        let cells = own.map(|own| own.cell);
        let cells = cells.filter(|cell| zone.ranges.iter().any(|own| own.contains(*cell)));
        let cells: Vec<_> = cells.collect();
        for cell in cells {
            let at = self.comment_address(CellKey::new(zone.sheet, cell))?;
            self.edit(&Edit::Delete { at })?;
        }
        Ok(())
    }

    pub(super) fn of_comments(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let known: &[SheetComment] = self.book().comments(sheet);
        match member {
            "count" => Ok(Value::count(known.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = &known[place(needed(present(&index))?, known.len())?];
                Ok(Thing::Comment(CellKey::new(sheet, own.cell)).value())
            }
            "parent" => Ok(Thing::Sheet(sheet).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_comment(
        &mut self,
        key: CellKey,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.book().comment_at(key).ok_or(Fault::OBJECT)?;
        let known = own.thread.remark.text.clone();
        match member {
            "" | "text" => {
                let [text, start, overwrite] = arranged(given, ["text", "start", "overwrite"])?;
                let Some(text) = present(&text) else {
                    return Ok(Value::text(known));
                };
                let text = self.text(text)?;
                let whole = match crate::given::whole(&start)? {
                    None => text,
                    Some(start) => {
                        let letters: Vec<char> = known.chars().collect();
                        let at = usize::try_from(start - 1).map_err(|_| Fault::ARGUMENT)?;
                        let at = at.min(letters.len());
                        let is_over = truth(&overwrite, self.locale())?.unwrap_or(false);
                        let rest = match is_over {
                            true => (at + text.chars().count()).min(letters.len()),
                            false => at,
                        };
                        let head: String = letters[..at].iter().collect();
                        let tail: String = letters[rest..].iter().collect();
                        head + &text + &tail
                    }
                };
                self.edit(&Edit::SetText {
                    at: self.comment_address(key)?,
                    text: whole.clone(),
                })?;
                Ok(Value::text(whole))
            }
            "author" => Ok(Value::from(own.thread.remark.signature.author.as_str())),
            "delete" => {
                nothing(given)?;
                self.edit(&Edit::Delete {
                    at: self.comment_address(key)?,
                })?;
                Ok(Value::Empty)
            }
            "visible" => Ok(Value::Boolean(false)),
            "parent" => {
                let zone = self.zone(key.sheet, Range::cell(key.cell));
                Ok(Thing::Range(zone).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Места ссылок, которые касаются диапазона.
    fn links_in(&self, zone: &Zone) -> Vec<CellKey> {
        let own = self.book().links(zone.sheet).iter();
        let own = own.filter(|own| {
            let mut ranges = zone.ranges.iter();
            ranges.any(|range| range.intersection(&own.range).is_some())
        });
        own.map(|own| CellKey::new(zone.sheet, own.range.start))
            .collect()
    }

    pub(super) fn of_links(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.links_in(zone).len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let known = self.links_in(zone);
                let own = known[place(needed(present(&index))?, known.len())?];
                Ok(Thing::Link(own).value())
            }
            "add" => {
                let names = [
                    "anchor",
                    "address",
                    "subaddress",
                    "screentip",
                    "texttodisplay",
                ];
                let [anchor, address, part, tip, shown] = arranged(given, names)?;
                let Some(Thing::Range(target)) = anchor.foreign() else {
                    return Err(Fault::TYPE);
                };
                let target = self.current(target)?;
                let locale = self.locale();
                let address = text(&address, locale)?.unwrap_or_default();
                let part = text(&part, locale)?.unwrap_or_default();
                if let Some(own) = present(&shown) {
                    let first = self.zone(target.sheet, Range::cell(target.first().start));
                    self.write(&first, own, self.language)?;
                }
                self.edit(&Edit::SetLink {
                    at: self.address(target.sheet, target.first()),
                    find: None,
                    url: Some(joined(&address, &part)),
                    tip: text(&tip, locale)?,
                })?;
                Ok(Thing::Link(target.key()).value())
            }
            "delete" => {
                self.clear_links(zone)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_link(
        &mut self,
        key: CellKey,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let own = self.book().link_at(key).ok_or(Fault::OBJECT)?;
        let (address, part) = halves(&own.target);
        match member {
            "address" => Ok(Value::from(address)),
            "subaddress" => Ok(Value::from(part)),
            "" | "name" => Ok(Value::text(joined(address, part))),
            "screentip" => Ok(Value::from(own.tip.as_str())),
            "texttodisplay" => Ok(Value::text(self.book().shown(key, self.language).text)),
            "range" => Ok(Thing::Range(self.zone(key.sheet, own.range)).value()),
            "parent" => Ok(Thing::Sheet(key.sheet).value()),
            "delete" => {
                let zone = self.zone(key.sheet, own.range);
                self.clear_links(&zone)?;
                Ok(Value::Empty)
            }
            "follow" => Err(self.unsupported(OPEN)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_link(
        &mut self,
        key: CellKey,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let own = self.book().link_at(key).ok_or(Fault::OBJECT)?.clone();
        let (address, part) = halves(&own.target);
        let text = self.text(value)?;
        let (url, tip) = match member {
            "address" => (joined(&text, part), own.tip.clone()),
            "subaddress" => (joined(address, &text), own.tip.clone()),
            "screentip" => (joined(address, part), text),
            "texttodisplay" => {
                let first = self.zone(key.sheet, Range::cell(own.range.start));
                return self.write(&first, value, self.language);
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.edit(&Edit::SetLink {
            at: self.address(key.sheet, own.range),
            find: None,
            url: Some(url),
            tip: Some(tip),
        })
    }

    pub(super) fn clear_links(&mut self, zone: &Zone) -> Result<(), Fault> {
        for range in &zone.ranges {
            let own = self.book().links(zone.sheet).iter();
            let is_touched = own
                .into_iter()
                .any(|own| own.range.intersection(range).is_some());
            if is_touched {
                let edit = self.book().remove_link(&chosen(zone, *range));
                self.commit(edit)?;
            }
        }
        Ok(())
    }
}
