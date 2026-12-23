//! Свойства и методы элементов формы.

use ro_basic::value::Value;
use ro_basic::{Fault, Given, Locale};
use ro_macros::{Control, ControlKind};

use super::Forms;
use super::members::{paint, side};
use super::thing::Place;
use crate::color;
use crate::given::{arranged, given as known, needed, nothing, number, whole};
use crate::suite::Suite;

/// Смещение элемента: форма бывает прокручена, поэтому оно и отрицательное.
fn offset(value: &Value, locale: Locale) -> Result<Option<f64>, Fault> {
    let own = number(value, locale)?;
    match own.is_none_or(|own| own.abs() <= 30_000.0) {
        true => Ok(own),
        false => Err(Fault::ARGUMENT),
    }
}

fn is_mark(kind: ControlKind) -> bool {
    matches!(
        kind,
        ControlKind::CheckBox | ControlKind::OptionButton | ControlKind::ToggleButton
    )
}

fn is_list(kind: ControlKind) -> bool {
    matches!(kind, ControlKind::ListBox | ControlKind::ComboBox)
}

/// Значение элемента — положение: ползунок, счётчик, страница.
fn is_position(kind: ControlKind) -> bool {
    matches!(
        kind,
        ControlKind::ScrollBar
            | ControlKind::SpinButton
            | ControlKind::MultiPage
            | ControlKind::TabStrip
    )
}

/// Имена параметров `Move`.
const MOVE: [&str; 5] = ["left", "top", "width", "height", "layout"];

impl Forms {
    pub(super) fn of_item(
        &mut self,
        (pane, at): (usize, usize),
        member: &str,
        given: &[Given],
        suite: &mut dyn Suite,
    ) -> Result<Value, Fault> {
        let own = &self.panes[pane].items[at];
        let control = &own.control;
        let kind = control.kind;
        Ok(match member {
            "name" => Value::text(control.name.as_str()),
            // У надписи, кнопки и рамки главное свойство — подпись.
            "caption" => Value::text(control.caption.as_str()),
            "" if matches!(kind, ControlKind::Label | ControlKind::Frame) => {
                Value::text(control.caption.as_str())
            }
            "" | "value" => self.main(pane, at),
            "text" => match kind {
                ControlKind::ListBox => {
                    let row = own.index();
                    let text = row.and_then(|row| own.cell(row, own.text_column()));
                    Value::text(text.unwrap_or_default())
                }
                _ => Value::text(control.value.as_str()),
            },
            "tag" => Value::text(control.tag.as_str()),
            "controltiptext" => Value::text(control.tip.as_str()),
            "groupname" => Value::text(control.group.as_str()),
            "controlsource" => Value::text(control.source.as_str()),
            "rowsource" => Value::text(control.rows.as_str()),
            "enabled" => Value::Boolean(control.is_enabled),
            "visible" => Value::Boolean(control.is_visible),
            "locked" => Value::Boolean(control.is_locked),
            "default" => Value::Boolean(control.is_default),
            "cancel" => Value::Boolean(control.is_cancel),
            "multiline" => Value::Boolean(control.is_multiline),
            "maxlength" => Value::Long(i32::try_from(control.limit).unwrap_or(i32::MAX)),
            "passwordchar" => Value::text(control.password.map(String::from).unwrap_or_default()),
            "left" => Value::Single(control.placement.left as f32),
            "top" => Value::Single(control.placement.top as f32),
            "width" => Value::Single(control.placement.width as f32),
            "height" => Value::Single(control.placement.height as f32),
            "tabindex" => Value::Integer(control.tab_index),
            "backcolor" => {
                let usual = match kind {
                    ControlKind::TextBox | ControlKind::ListBox | ControlKind::ComboBox => [255; 3],
                    _ => [240; 3],
                };
                color::to_value(control.background.unwrap_or(usual))
            }
            "forecolor" => color::to_value(control.color.unwrap_or_default()),
            "min" | "max" if control.range.is_some() => {
                let [least, most] = control.range.unwrap_or_default();
                Value::Long(if member == "min" { least } else { most })
            }
            "smallchange" => Value::Long(control.steps[0]),
            "largechange" => Value::Long(control.steps[1]),
            "font" => self.value(pane, Place::Font(at)),
            "fontname" | "fontsize" | "fontbold" | "fontitalic" | "fontunderline" => {
                self.of_font(pane, at, &member[4..])?
            }
            "parent" => match own.parent {
                Some(parent) => self.value(pane, Place::Item(parent)),
                None => Value::object(self.handle(pane, Place::Window)),
            },
            "index" if kind == ControlKind::Page => {
                let mut all = self.panes[pane].inside(own.parent);
                Value::count(all.position(|(page, _)| page == at).unwrap_or_default())
            }
            "linecount" => Value::count(control.value.split('\n').count()),
            "textlength" => Value::count(control.value.chars().count()),
            "seltext" => Value::from(""),
            "controls" => match given {
                [] => self.value(pane, Place::Controls(Some(at))),
                _ => return self.of_controls(pane, Some(at), "item", given),
            },
            "pages" if kind == ControlKind::MultiPage => match given {
                [] => self.value(pane, Place::Pages(at)),
                _ => return self.of_pages(pane, at, "item", given),
            },
            "tabs" if kind == ControlKind::TabStrip => match given {
                [] => self.value(pane, Place::Tabs(at)),
                _ => return self.of_tabs(pane, at, "item", given),
            },
            "selecteditem" if is_position(kind) => {
                let index = usize::try_from(control.position).map_err(|_| Fault::SUBSCRIPT)?;
                match kind {
                    ControlKind::MultiPage => {
                        let page = self.panes[pane].inside(Some(at)).nth(index);
                        let (page, _) = page.ok_or(Fault::SUBSCRIPT)?;
                        self.value(pane, Place::Item(page))
                    }
                    _ => self.value(pane, Place::Tab(at, index)),
                }
            }
            "setfocus" => {
                nothing(given)?;
                if !self.panes[pane].is_live(at) {
                    return Err(Fault::ARGUMENT.about("SetFocus"));
                }
                self.panes[pane].focus = Some(at);
                self.touched = None;
                self.is_changed = true;
                Value::Empty
            }
            "move" => {
                let [left, top, width, height, _] = arranged(given, MOVE)?;
                let locale = self.locale;
                let own = &mut self.panes[pane].items[at].control.placement;
                own.left = offset(&left, locale)?.unwrap_or(own.left);
                own.top = offset(&top, locale)?.unwrap_or(own.top);
                own.width = side(&width, locale)?.unwrap_or(own.width);
                own.height = side(&height, locale)?.unwrap_or(own.height);
                self.is_changed = true;
                Value::Empty
            }
            // Элементы не перекрываются, а список открывает сам пользователь.
            "zorder" | "dropdown" => Value::Empty,
            _ if is_list(kind) => return self.of_list((pane, at), member, given, suite),
            _ => match self.panes[pane].find(member) {
                // `Frame1.TextBox1`.
                Some(inner) if self.within(pane, Some(at)).contains(&inner) => {
                    self.value(pane, Place::Item(inner))
                }
                _ => self.switch(pane, Some(at), member)?,
            },
        })
    }

    /// Свойство `Value`.
    fn main(&self, pane: usize, at: usize) -> Value {
        let own = &self.panes[pane].items[at];
        let control = &own.control;
        match control.kind {
            kind if is_mark(kind) => own.is_on().map_or(Value::Null, Value::Boolean),
            kind if is_position(kind) => Value::Long(control.position),
            ControlKind::CommandButton => Value::Boolean(false),
            kind if is_list(kind) => match own.index() {
                Some(row) if !(control.is_multiple && kind == ControlKind::ListBox) => {
                    match usize::from(control.bound).checked_sub(1) {
                        Some(column) => Value::text(own.cell(row, column).unwrap_or_default()),
                        None => Value::count(row),
                    }
                }
                _ if kind == ControlKind::ComboBox => Value::text(control.value.as_str()),
                _ => Value::Null,
            },
            _ => Value::text(control.value.as_str()),
        }
    }

    pub(super) fn set_item(
        &mut self,
        (pane, at): (usize, usize),
        member: &str,
        given: &[Given],
        value: &Value,
        suite: &mut dyn Suite,
    ) -> Result<(), Fault> {
        let locale = self.locale;
        let text = || Ok::<_, Fault>(value.to_text(locale)?.to_string());
        let control: &mut Control = &mut self.panes[pane].items[at].control;
        let kind = control.kind;
        match member {
            "caption" => control.caption = text()?,
            "" if matches!(kind, ControlKind::Label | ControlKind::Frame) => {
                control.caption = text()?;
            }
            "" | "value" | "text" => return self.set_main(pane, at, member == "text", value),
            "name" => control.name = text()?,
            "tag" => control.tag = text()?,
            "controltiptext" => control.tip = text()?,
            "groupname" => control.group = text()?,
            "controlsource" | "rowsource" => {
                match member {
                    "rowsource" => control.rows = text()?,
                    _ => control.source = text()?,
                }
                return self.fill(pane, at, suite);
            }
            "enabled" => control.is_enabled = value.truth(locale)?,
            "visible" => control.is_visible = value.truth(locale)?,
            "locked" => control.is_locked = value.truth(locale)?,
            "default" => control.is_default = value.truth(locale)?,
            "cancel" => control.is_cancel = value.truth(locale)?,
            "multiline" => control.is_multiline = value.truth(locale)?,
            "maxlength" => {
                let own = u32::try_from(value.whole()?);
                control.limit = own.map_err(|_| Fault::ARGUMENT)?;
            }
            "passwordchar" => control.password = text()?.chars().next(),
            "left" => control.placement.left = needed(offset(value, locale)?)?,
            "top" => control.placement.top = needed(offset(value, locale)?)?,
            "width" => control.placement.width = needed(side(value, locale)?)?,
            "height" => control.placement.height = needed(side(value, locale)?)?,
            "tabindex" => {
                let own = i16::try_from(value.whole()?);
                control.tab_index = own.map_err(|_| Fault::ARGUMENT)?;
            }
            "backcolor" => control.background = paint(value)?,
            "forecolor" => control.color = paint(value)?,
            "min" | "max" if control.range.is_some() => {
                let own = value.long(locale)?;
                let [least, most] = control.range.unwrap_or_default();
                let range = match member {
                    "min" => [own, most],
                    _ => [least, own],
                };
                control.range = Some(range);
                let [one, two] = range;
                control.position = control.position.clamp(one.min(two), one.max(two));
            }
            "smallchange" => control.steps[0] = value.long(locale)?,
            "largechange" => control.steps[1] = value.long(locale)?,
            "fontname" | "fontsize" | "fontbold" | "fontitalic" | "fontunderline" => {
                return self.set_font(pane, at, &member[4..], value);
            }
            _ if is_list(kind) => return self.set_list((pane, at), member, given, value),
            _ => return self.turn(pane, Some(at), member, value),
        }
        Ok(())
    }

    /// Значение из кода. События идут такие же, как при правке рукой.
    fn set_main(
        &mut self,
        pane: usize,
        at: usize,
        is_text: bool,
        value: &Value,
    ) -> Result<(), Fault> {
        let locale = self.locale;
        let own = &self.panes[pane].items[at];
        let kind = own.control.kind;
        let mut events: Vec<(usize, &'static str)> = Vec::new();
        if is_mark(kind) {
            let mark = match value {
                Value::Null => "",
                other => match other.truth(locale)? {
                    true => "1",
                    false => "0",
                },
            };
            if own.control.value == mark {
                return Ok(());
            }
            events.push((at, "change"));
            if kind == ControlKind::OptionButton && mark == "1" {
                for other in self.panes[pane].rivals(at) {
                    self.panes[pane].items[other].control.value = "0".to_owned();
                    events.push((other, "change"));
                }
            }
            self.panes[pane].items[at].control.value = mark.to_owned();
            events.push((at, "click"));
        } else if is_position(kind) {
            let position = value.long(locale)?;
            let count = match kind {
                ControlKind::MultiPage => self.panes[pane].inside(Some(at)).count(),
                _ => own.control.tabs.len(),
            };
            let is_known = match own.control.range {
                Some([one, two]) => (one.min(two)..=one.max(two)).contains(&position),
                None => usize::try_from(position).is_ok_and(|own| own < count),
            };
            if !is_known {
                return Err(Fault::ARGUMENT);
            }
            let own = &mut self.panes[pane].items[at].control;
            if std::mem::replace(&mut own.position, position) != position {
                events.push((at, "change"));
            }
        } else if kind == ControlKind::CommandButton {
            if value.truth(locale)? {
                events.push((at, "click"));
            }
        } else if kind == ControlKind::ListBox || kind == ControlKind::ComboBox && !is_text {
            let text = match value {
                Value::Null => None,
                other => Some(other.to_text(locale)?.to_string()),
            };
            let bound = usize::from(own.control.bound);
            let row = text.as_ref().and_then(|text| {
                let mut all = 0..own.rows.len();
                match (is_text, bound.checked_sub(1)) {
                    (true, _) => all.find(|row| own.cell(*row, own.text_column()) == Some(text)),
                    (_, Some(column)) => all.find(|row| own.cell(*row, column) == Some(text)),
                    (_, None) => text.parse().ok().filter(|row| all.contains(row)),
                }
            });
            if row.is_none() && text.as_ref().is_some_and(|own| !own.is_empty()) {
                // Своего текста у списка быть не может.
                if kind == ControlKind::ListBox || own.control.is_strict {
                    return Err(Fault::PROPERTY.about("Value"));
                }
            }
            let own = &mut self.panes[pane].items[at];
            let before = (own.chosen.clone(), own.control.value.clone());
            match (row, text) {
                (None, Some(text)) if kind == ControlKind::ComboBox => own.write(text),
                _ => own.choose(row),
            }
            if before != (own.chosen.clone(), own.control.value.clone()) {
                events.push((at, "change"));
                if row.is_some() {
                    events.push((at, "click"));
                }
            }
        } else if matches!(kind, ControlKind::TextBox | ControlKind::ComboBox) {
            let mut text = value.to_text(locale)?.to_string();
            if own.control.limit > 0 {
                text = text.chars().take(own.control.limit as usize).collect();
            }
            if own.control.value != text {
                self.panes[pane].items[at].write(text);
                events.push((at, "change"));
            }
        } else {
            return Err(Fault::MEMBER.about("Value"));
        }
        for (at, name) in events {
            let event = self.event(pane, Some(at), name, Vec::new());
            self.notify(event);
        }
        Ok(())
    }

    pub(super) fn of_font(&self, pane: usize, at: usize, member: &str) -> Result<Value, Fault> {
        let own = &self.panes[pane].items[at].control.font;
        Ok(match member {
            "" | "name" => Value::text(own.name.as_str()),
            "size" => Value::Currency((own.size * 10_000.0).round() as i64),
            "bold" => Value::Boolean(own.is_bold),
            "italic" => Value::Boolean(own.is_italic),
            "underline" => Value::Boolean(own.is_underlined),
            "weight" => Value::Integer(if own.is_bold { 700 } else { 400 }),
            "strikethrough" => Value::Boolean(false),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_font(
        &mut self,
        pane: usize,
        at: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let locale = self.locale;
        let own = &mut self.panes[pane].items[at].control.font;
        match member {
            "" | "name" => own.name = value.to_text(locale)?.to_string(),
            "size" => {
                let size = value.number_in(locale)?;
                if !(1.0..=400.0).contains(&size) {
                    return Err(Fault::ARGUMENT);
                }
                own.size = size;
            }
            "bold" => own.is_bold = value.truth(locale)?,
            "italic" => own.is_italic = value.truth(locale)?,
            "underline" => own.is_underlined = value.truth(locale)?,
            "weight" => own.is_bold = value.whole()? >= 700,
            _ => return Err(Fault::MEMBER.about(member)),
        }
        Ok(())
    }

    pub(super) fn of_pages(
        &self,
        pane: usize,
        at: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let mut pages = self.panes[pane].inside(Some(at));
        match member {
            "count" => Ok(Value::count(pages.count())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let page = match known(&index).ok_or(Fault::OPTIONAL)? {
                    Value::Text(name) => {
                        let name = name.to_lowercase();
                        pages.find(|(_, own)| own.control.name.to_lowercase() == name)
                    }
                    index => usize::try_from(index.whole()?)
                        .ok()
                        .and_then(|index| pages.nth(index)),
                };
                let (page, _) = page.ok_or(Fault::ARGUMENT)?;
                Ok(self.value(pane, Place::Item(page)))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_tabs(
        &mut self,
        pane: usize,
        at: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let locale = self.locale;
        let tabs = &mut self.panes[pane].items[at].control.tabs;
        let index = |value: &Value| {
            let own = whole(value)?.and_then(|own| usize::try_from(own).ok());
            own.filter(|own| *own < tabs.len()).ok_or(Fault::ARGUMENT)
        };
        match member {
            "count" => Ok(Value::count(tabs.len())),
            "" | "item" => {
                let [own] = arranged(given, ["index"])?;
                let index = index(&own)?;
                Ok(self.value(pane, Place::Tab(at, index)))
            }
            "add" => {
                let [name, caption, _] = arranged(given, ["bstrname", "bstrcaption", "lindex"])?;
                let caption = known(&caption).or(known(&name));
                let caption = caption.map(|own| own.to_text(locale)).transpose()?;
                let title = format!("Tab{}", tabs.len() + 1);
                if tabs.len() >= 1_000 {
                    return Err(Fault::MEMORY);
                }
                tabs.push(caption.map_or(title, |own| own.to_string()));
                let index = tabs.len() - 1;
                self.is_changed = true;
                Ok(self.value(pane, Place::Tab(at, index)))
            }
            "remove" => {
                let [own] = arranged(given, ["varg"])?;
                let index = index(&own)?;
                tabs.remove(index);
                self.is_changed = true;
                Ok(Value::Empty)
            }
            "clear" => {
                tabs.clear();
                self.is_changed = true;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_tab(
        &self,
        pane: usize,
        at: usize,
        index: usize,
        member: &str,
    ) -> Result<Value, Fault> {
        let tabs = &self.panes[pane].items[at].control.tabs;
        let own = tabs.get(index).ok_or(Fault::SUBSCRIPT)?;
        match member {
            "" | "caption" | "name" => Ok(Value::text(own.as_str())),
            "index" => Ok(Value::count(index)),
            "enabled" | "visible" => Ok(Value::Boolean(true)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_tab(
        &mut self,
        pane: usize,
        at: usize,
        index: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let tabs = &mut self.panes[pane].items[at].control.tabs;
        let own = tabs.get_mut(index).ok_or(Fault::SUBSCRIPT)?;
        match member {
            "caption" => *own = value.to_text(self.locale)?.to_string(),
            _ => return Err(Fault::MEMBER.about(member)),
        }
        Ok(())
    }
}
