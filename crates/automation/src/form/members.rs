//! Свойства и методы самого окна формы и собрания элементов.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_macros::{Control, ControlKind, Placement};

use super::Forms;
use super::pane::Item;
use super::thing::Place;
use crate::color;
use crate::given::{arranged, given as known, nothing, number, text, truth};
use crate::suite::unsupported;

/// Больше элементов код на форму не добавит.
const MAX_ITEMS: usize = 5_000;

/// Имена, которые в коде формы пишут без `Me`.
const NAMES: [&str; 19] = [
    "activecontrol",
    "backcolor",
    "caption",
    "controls",
    "enabled",
    "height",
    "hide",
    "insideheight",
    "insidewidth",
    "move",
    "name",
    "repaint",
    "show",
    "startupposition",
    "tag",
    "top",
    "visible",
    "width",
    "zoom",
];

pub(super) fn is_known(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Свойства, которые программа помнит, но не показывает, и их начальные
/// значения.
fn inert(name: &str) -> Option<Value> {
    Some(match name {
        "startupposition" | "backstyle" | "selectionmargin" => Value::Long(1),
        "zoom" => Value::Long(100),
        "tabstop" | "takefocusonclick" | "wordwrap" | "integralheight" | "autowordselect"
        | "hideselection" | "drawbuffer" => Value::Boolean(true),
        "autosize" | "autotab" | "enterkeybehavior" | "tabkeybehavior" | "matchrequired"
        | "picturetiling" | "whatsthisbutton" | "whatsthishelp" | "rightalign" => {
            Value::Boolean(false)
        }
        "accelerator" => Value::from(""),
        "listrows" => Value::Long(8),
        "textalign" | "matchentry" => Value::Long(1),
        "borderstyle"
        | "bordercolor"
        | "specialeffect"
        | "mousepointer"
        | "liststyle"
        | "dropbuttonstyle"
        | "showdropbuttonwhen"
        | "scrollbars"
        | "enterfieldbehavior"
        | "dragbehavior"
        | "imemode"
        | "pictureposition"
        | "picturealignment"
        | "picturesizemode"
        | "helpcontextid"
        | "listwidth"
        | "topindex"
        | "selstart"
        | "sellength"
        | "orientation"
        | "scrolltop"
        | "scrollleft"
        | "scrollheight"
        | "scrollwidth"
        | "keepscrollbarsvisible"
        | "delay"
        | "cycle"
        | "tabfixedwidth"
        | "tabfixedheight"
        | "taborientation"
        | "proportionalthumb" => Value::Long(0),
        "left" | "top" => Value::Single(0.0),
        _ => return None,
    })
}

impl Forms {
    pub(super) fn switch(
        &self,
        pane: usize,
        at: Option<usize>,
        member: &str,
    ) -> Result<Value, Fault> {
        let known = self.switches.get(&(pane, at));
        let known = known.and_then(|own| own.get(member));
        known
            .or_else(|| inert(member))
            .ok_or_else(|| Fault::MEMBER.about(member))
    }

    pub(super) fn turn(
        &mut self,
        pane: usize,
        at: Option<usize>,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        inert(member).ok_or_else(|| Fault::MEMBER.about(member))?;
        let own = self.switches.entry((pane, at)).or_default();
        own.set(member, value.clone());
        Ok(())
    }

    pub(super) fn of_window(
        &mut self,
        pane: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = &self.panes[pane];
        Ok(match member {
            "" | "name" => Value::text(own.name.as_str()),
            "caption" => Value::text(own.caption.as_str()),
            "tag" => Value::text(own.tag.as_str()),
            "width" | "insidewidth" => Value::Single(own.width as f32),
            "height" | "insideheight" => Value::Single(own.height as f32),
            "backcolor" => color::to_value(own.background.unwrap_or([240; 3])),
            "enabled" => Value::Boolean(own.is_enabled),
            "visible" => Value::Boolean(own.is_shown),
            "activecontrol" => match own.focus {
                Some(at) => self.value(pane, Place::Item(at)),
                None => Value::NOTHING,
            },
            "controls" => match given {
                [] => self.value(pane, Place::Controls(None)),
                _ => self.of_controls(pane, None, "item", given)?,
            },
            "show" => {
                let [is_modal] = arranged(given, ["modal"])?;
                let is_modal = truth(&is_modal, self.locale)?.unwrap_or(true);
                let own = &mut self.panes[pane];
                (own.is_shown, own.is_modal) = (true, is_modal);
                own.focus = None;
                self.order.retain(|known| *known != pane);
                self.order.push(pane);
                self.is_changed = true;
                let event = self.event(pane, None, "activate", Vec::new());
                self.notify(event);
                Value::Empty
            }
            // Закрытие машина уже согласовала с обработчиком `QueryClose`.
            "hide" | "unload" => {
                nothing(given)?;
                self.panes[pane].is_shown = false;
                self.order.retain(|known| *known != pane);
                self.is_changed = true;
                Value::Empty
            }
            "repaint" => {
                nothing(given)?;
                self.is_changed = true;
                Value::Empty
            }
            // Место окна на экране выбирает программа.
            "move" => {
                let [_, _, width, height] = arranged(given, ["left", "top", "width", "height"])?;
                let [width, height] = [side(&width, self.locale)?, side(&height, self.locale)?];
                let own = &mut self.panes[pane];
                own.width = width.unwrap_or(own.width);
                own.height = height.unwrap_or(own.height);
                self.is_changed = true;
                Value::Empty
            }
            "printform" => {
                let text = Phrase::new(
                    "печать формы не поддержана",
                    "printing a form is not supported",
                );
                return Err(unsupported(text, self.locale.language));
            }
            _ => match own.find(member) {
                Some(at) => self.value(pane, Place::Item(at)),
                None => self.switch(pane, None, member)?,
            },
        })
    }

    pub(super) fn set_window(
        &mut self,
        pane: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let locale = self.locale;
        let own = &mut self.panes[pane];
        match member {
            "caption" => own.caption = value.to_text(locale)?.to_string(),
            "tag" => own.tag = value.to_text(locale)?.to_string(),
            "width" => own.width = side(value, locale)?.unwrap_or(own.width),
            "height" => own.height = side(value, locale)?.unwrap_or(own.height),
            "backcolor" => own.background = paint(value)?,
            "enabled" => own.is_enabled = value.truth(locale)?,
            _ => return self.turn(pane, None, member, value),
        }
        Ok(())
    }

    pub(super) fn of_controls(
        &mut self,
        pane: usize,
        parent: Option<usize>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        Ok(match member {
            "count" => Value::count(self.within(pane, parent).len()),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let all = self.within(pane, parent);
                let at = match known(&index).ok_or(Fault::OPTIONAL)? {
                    Value::Text(name) => {
                        let name = name.to_lowercase();
                        let own = &self.panes[pane].items;
                        let mut all = all.into_iter();
                        all.find(|at| own[*at].control.name.to_lowercase() == name)
                    }
                    // Здесь счёт идёт от нуля.
                    index => {
                        let at = usize::try_from(index.whole()?).ok();
                        at.and_then(|at| all.get(at).copied())
                    }
                };
                self.value(pane, Place::Item(at.ok_or(Fault::ARGUMENT)?))
            }
            "add" => {
                let [class, name, is_visible] = arranged(given, ["bstrprogid", "name", "visible"])?;
                let class = text(&class, self.locale)?.ok_or(Fault::OPTIONAL)?;
                let kind = kind(&class).ok_or(Fault::CREATE.about(class))?;
                let own = &mut self.panes[pane];
                if own.items.len() >= MAX_ITEMS {
                    return Err(Fault::MEMORY);
                }
                let name = match text(&name, self.locale)?.filter(|own| !own.is_empty()) {
                    Some(name) => name,
                    None => {
                        let mut names = (1..).map(|number| format!("{}{number}", kind.id()));
                        let is_free = |name: &String| own.find(&name.to_lowercase()).is_none();
                        names.find(is_free).unwrap_or_default()
                    }
                };
                if own.find(&name.to_lowercase()).is_some() {
                    return Err(Fault::ARGUMENT.about(name));
                }
                let control = Control {
                    name,
                    kind,
                    placement: size(kind),
                    is_visible: truth(&is_visible, self.locale)?.unwrap_or(true),
                    range: match kind {
                        ControlKind::ScrollBar => Some([0, 32_767]),
                        ControlKind::SpinButton => Some([0, 100]),
                        _ => None,
                    },
                    ..Control::default()
                };
                own.items.push(Item::new(control, parent));
                let at = own.items.len() - 1;
                self.is_changed = true;
                self.value(pane, Place::Item(at))
            }
            "remove" | "clear" => {
                let gone = match member {
                    "clear" => self.within(pane, parent),
                    _ => {
                        let own = self.of_controls(pane, parent, "item", given)?;
                        match own.foreign::<super::Handle>().map(|own| own.place) {
                            Some(Place::Item(at)) => vec![at],
                            _ => return Err(Fault::ARGUMENT),
                        }
                    }
                };
                let own = &mut self.panes[pane];
                for at in gone {
                    own.items[at].is_gone = true;
                    own.focus = own.focus.filter(|own| *own != at);
                }
                self.is_changed = true;
                Value::Empty
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }
}

/// Размер в пунктах.
pub(super) fn side(value: &Value, locale: ro_basic::Locale) -> Result<Option<f64>, Fault> {
    let own = number(value, locale)?;
    match own.is_none_or(|own| (0.0..=10_000.0).contains(&own)) {
        true => Ok(own),
        false => Err(Fault::ARGUMENT),
    }
}

/// Цвет. Системный, у которого значения нет, возвращает обычный.
pub(super) fn paint(value: &Value) -> Result<Option<[u8; 3]>, Fault> {
    match value.whole()? {
        0.. => color::from_value(value).map(Some),
        _ => Ok(None),
    }
}

/// `Forms.TextBox.1`.
fn kind(class: &str) -> Option<ControlKind> {
    let mut parts = class.split('.');
    let own = match (parts.next()?, parts.next()) {
        (library, Some(name)) if library.eq_ignore_ascii_case("forms") => name,
        _ => return None,
    };
    let kinds = [
        ControlKind::Label,
        ControlKind::TextBox,
        ControlKind::ComboBox,
        ControlKind::ListBox,
        ControlKind::CheckBox,
        ControlKind::OptionButton,
        ControlKind::ToggleButton,
        ControlKind::CommandButton,
        ControlKind::Frame,
        ControlKind::MultiPage,
        ControlKind::TabStrip,
        ControlKind::ScrollBar,
        ControlKind::SpinButton,
        ControlKind::Image,
    ];
    let mut kinds = kinds.into_iter();
    kinds.find(|kind| kind.id().eq_ignore_ascii_case(own))
}

/// Обычный размер нового элемента.
fn size(kind: ControlKind) -> Placement {
    let (width, height) = match kind {
        ControlKind::CheckBox | ControlKind::OptionButton => (108.0, 18.0),
        ControlKind::ListBox | ControlKind::Image => (72.0, 72.0),
        ControlKind::Frame | ControlKind::MultiPage | ControlKind::TabStrip => (144.0, 108.0),
        ControlKind::CommandButton | ControlKind::ToggleButton => (72.0, 24.0),
        ControlKind::ScrollBar | ControlKind::SpinButton => (12.0, 60.0),
        _ => (72.0, 18.0),
    };
    Placement {
        width,
        height,
        ..Placement::default()
    }
}
