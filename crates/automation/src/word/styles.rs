//! Стили документа.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::{Language, Phrase};
use ro_writer::{Alignment, FormatChange, Position, StyleChange, StyleEdit, StyleKind};

use super::Word;
use super::thing::{FontOwner, FormatOwner, Span, Thing};
use super::write::selection;
use crate::given::{arranged, given as present, needed, nothing, place, whole};

const ABSENT: Phrase = Phrase::new(
    "такого стиля нет в документе",
    "the document has no such style",
);

impl Word {
    /// Идентификатор стиля по имени, номеру `wdStyle…` или объекту.
    pub(super) fn style_id(&self, value: &Value) -> Result<String, Fault> {
        let model = self.model();
        let found = match value {
            Value::Object(_) => match value.foreign::<Thing>() {
                Some(Thing::Style(id)) => model.style(id),
                _ => return Err(Fault::TYPE),
            },
            Value::Text(name) => {
                let name = name.trim().to_lowercase();
                let same = |other: &str| other.to_lowercase() == name;
                model.styles.iter().find(|style| {
                    let mut shown = Language::ALL.iter().map(|own| style.display_name(*own));
                    same(&style.name) || same(&style.id) || shown.any(|own| same(&own))
                })
            }
            _ => {
                let named = |name: &str| {
                    let mut own = model.styles.iter();
                    own.find(|own| own.name.eq_ignore_ascii_case(name))
                };
                match value.whole()? {
                    -1 => model
                        .default_style
                        .as_deref()
                        .and_then(|id| model.style(id)),
                    own @ -10..=-2 => model.heading_style((-1 - own) as u8),
                    -63 => named("title"),
                    -75 => named("subtitle"),
                    -180 => named("list paragraph"),
                    -181 => named("quote"),
                    -35 => named("caption"),
                    -32 => named("header"),
                    -33 => named("footer"),
                    _ => None,
                }
            }
        };
        let own = found.ok_or_else(|| self.unsupported(ABSENT))?;
        Ok(own.id.clone())
    }

    pub(super) fn assign_style(&mut self, span: Span, id: &str) -> Result<(), Fault> {
        let model = self.model();
        let style = model.style(id).ok_or(Fault::OBJECT)?;
        let edit = match style.kind {
            StyleKind::Paragraph => model.set_style(&selection(span), Some(id)),
            StyleKind::Character => {
                let change = FormatChange::Style(Some(id.to_owned()));
                model.set_format(&selection(span), change)
            }
        };
        self.commit(edit)
    }

    /// Стиль отрезка. `None` — стили разные.
    pub(super) fn style_of(&self, span: Span) -> Option<String> {
        let model = self.model();
        // Стиль символов важнее стиля абзаца, если он у всего текста один.
        if !span.is_caret() {
            let looks = self.looks(span);
            let own = super::font::common(&looks, |own| own.style.clone()).flatten();
            if own.is_some() {
                return own;
            }
        }
        let range = super::place::touched(model, span);
        let own: Vec<_> = model.paragraphs()[range]
            .iter()
            .filter_map(|own| model.style_of(own))
            .collect();
        super::font::common(&own, |own| own.id.clone())
    }

    pub(super) fn of_styles(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.model().styles.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = needed(present(&index))?;
                let is_place = matches!(index, Value::Integer(own) if *own > 0)
                    || matches!(index, Value::Long(own) if *own > 0);
                let id = match is_place {
                    true => {
                        let styles = &self.model().styles;
                        styles[place(index, styles.len())?].id.clone()
                    }
                    false => self.style_id(index)?,
                };
                Ok(Thing::Style(id).value())
            }
            "add" => {
                let [name, kind] = arranged(given, ["name", "type"])?;
                let name = self.text(needed(present(&name))?)?;
                let kind = match whole(&kind)?.unwrap_or(1) {
                    1 => StyleKind::Paragraph,
                    2 => StyleKind::Character,
                    _ => {
                        return Err(self.unsupported(Phrase::new(
                            "макрос создаёт только стили абзаца и символов",
                            "a macro can only create paragraph and character styles",
                        )));
                    }
                };
                let model = self.model();
                let style = model.new_style(&name, kind, None);
                let style = style.map_err(|error| self.wrong(&error))?;
                let id = style.id.clone();
                let edit = self.model().add_style(style);
                self.commit(Ok(edit))?;
                Ok(Thing::Style(id).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_style(
        &mut self,
        id: &str,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let style = self.model().style(id).ok_or(Fault::OBJECT)?;
        let linked = |own: &Option<String>| match own {
            Some(own) => Thing::Style(own.clone()).value(),
            None => Value::from(""),
        };
        Ok(match member {
            "" | "namelocal" => Value::from(&*style.display_name(self.language)),
            "type" => Value::Long(match style.kind {
                StyleKind::Paragraph => 1,
                StyleKind::Character => 2,
            }),
            "builtin" => Value::Boolean(!style.is_custom),
            "inuse" => Value::Boolean(true),
            "basestyle" => linked(&style.parent),
            "nextparagraphstyle" => match &style.next {
                Some(own) => Thing::Style(own.clone()).value(),
                None => Thing::Style(id.to_owned()).value(),
            },
            "font" => Thing::Font(FontOwner::Style(id.to_owned())).value(),
            "paragraphformat" => Thing::ParagraphFormat(FormatOwner::Style(id.to_owned())).value(),
            "delete" => {
                let at = Position::default();
                let edit = StyleEdit::Remove(id.to_owned());
                let edit = self.model().edit_style(&selection(Span::caret(at)), &edit);
                self.commit(edit)?;
                Value::Empty
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_style_member(
        &mut self,
        id: &str,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let change = match member {
            "namelocal" => StyleChange::Name(self.text(value)?),
            "basestyle" => match value {
                Value::Text(own) if own.is_empty() => StyleChange::Parent(None),
                _ => StyleChange::Parent(Some(self.style_id(value)?)),
            },
            "nextparagraphstyle" => StyleChange::Next(Some(self.style_id(value)?)),
            "font" => {
                return self.set_font(&FontOwner::Style(id.to_owned()), "", value);
            }
            // На документ эти признаки не влияют.
            "automaticallyupdate"
            | "quickstyle"
            | "priority"
            | "languageid"
            | "visibility"
            | "unhidewhenused" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        };
        let edit = self.model().change_style(id, &[change]);
        self.commit(edit)
    }
}

pub(super) fn alignment(value: &Value) -> Result<Alignment, Fault> {
    Ok(match value.whole()? {
        0 => Alignment::Start,
        1 => Alignment::Center,
        2 => Alignment::End,
        3 | 4 | 5 | 7 | 8 | 9 => Alignment::Justify,
        _ => return Err(Fault::ARGUMENT),
    })
}

pub(super) fn aligned(own: Alignment) -> i32 {
    match own {
        Alignment::Start => 0,
        Alignment::Center => 1,
        Alignment::End => 2,
        Alignment::Justify => 3,
    }
}
