//! `Font`: оформление символов.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_writer::{FormatChange, StyleChange, TextFormat};

use super::Word;
use super::find::Search;
use super::thing::{FontOwner, Place, Span, Thing};
use super::write::selection;
use crate::color;
use crate::given::nothing;

/// Значение, которым Word отвечает, когда оформление в отрезке разное.
pub(super) const MIXED: i32 = 9_999_999;
const TOGGLE: i64 = 9_999_998;
const AUTOMATIC: i64 = -16_777_216;

const LINES: Phrase = Phrase::new(
    "макрос умеет только простое подчёркивание одной линией",
    "a macro can only use a single plain underline",
);
const EFFECTS: Phrase = Phrase::new(
    "это свойство шрифта в документах пока не поддерживается",
    "this font property is not supported in documents yet",
);

/// Цвета `ColorIndex` в Word.
const PALETTE: [[u8; 3]; 16] = [
    [0, 0, 0],
    [0, 0, 255],
    [0, 255, 255],
    [0, 255, 0],
    [255, 0, 255],
    [255, 0, 0],
    [255, 255, 0],
    [255, 255, 255],
    [0, 0, 128],
    [0, 128, 128],
    [0, 128, 0],
    [128, 0, 128],
    [128, 0, 0],
    [128, 128, 0],
    [128, 128, 128],
    [192, 192, 192],
];

/// Прямое оформление, которое продолжает набираемый текст.
pub(super) fn carried(format: &TextFormat) -> Vec<FormatChange> {
    let own = [
        format.bold.map(FormatChange::Bold),
        format.italic.map(FormatChange::Italic),
        format.underline.map(FormatChange::Underline),
        format.strike.map(FormatChange::Strike),
        format.half_points.map(FormatChange::HalfPoints),
        format.color.map(FormatChange::Color),
        format.font.clone().map(FormatChange::Font),
    ];
    own.into_iter().flatten().collect()
}

fn applied(mut format: TextFormat, changes: &[FormatChange]) -> TextFormat {
    for change in changes {
        match change {
            FormatChange::Bold(own) => format.bold = Some(*own),
            FormatChange::Italic(own) => format.italic = Some(*own),
            FormatChange::Underline(own) => format.underline = Some(*own),
            FormatChange::Strike(own) => format.strike = Some(*own),
            FormatChange::HalfPoints(own) => format.half_points = Some(*own),
            FormatChange::Color(own) => format.color = Some(*own),
            FormatChange::Font(own) => format.font = Some(own.clone()),
            FormatChange::Style(own) => format.style.clone_from(own),
        }
    }
    format
}

/// Свойство, одинаковое у всего текста.
pub(super) fn common<T, V: PartialEq>(all: &[T], own: impl Fn(&T) -> V) -> Option<V> {
    let first = own(all.first()?);
    all.iter().all(|other| own(other) == first).then_some(first)
}

fn mixed(value: Option<Value>) -> Value {
    value.unwrap_or(Value::Long(MIXED))
}

fn flag(value: Option<bool>) -> Value {
    mixed(value.map(|own| Value::Long(if own { -1 } else { 0 })))
}

impl Word {
    /// Итоговое оформление текста отрезка без повторов подряд.
    pub(super) fn looks(&self, span: Span) -> Vec<TextFormat> {
        let model = self.model();
        let mut output: Vec<TextFormat> = Vec::new();
        for (id, range) in self.stretches(span) {
            let Ok(own) = model.paragraph(id) else {
                continue;
            };
            let mut at = 0;
            for run in own.content.runs() {
                let start = at;
                at += run.len;
                if at <= range.start || start >= range.end {
                    continue;
                }
                let format = model.text_format(own, &run.format);
                if output.last() != Some(&format) {
                    output.push(format);
                }
            }
        }
        if output.is_empty()
            && let Ok(own) = model.paragraph(span.start.paragraph)
        {
            let near = own.content.format_before(span.start.offset);
            output.push(model.text_format(own, &near));
        }
        output
    }

    fn formats(&self, owner: &FontOwner) -> Result<Vec<TextFormat>, Fault> {
        Ok(match owner {
            FontOwner::Text(place) => {
                let span = place.span();
                let own = self.looks(span);
                match span.is_caret() && *place == self.chosen {
                    true => {
                        let own = own.into_iter();
                        own.map(|own| applied(own, &self.typing)).collect()
                    }
                    false => own,
                }
            }
            FontOwner::Style(id) => {
                let style = self.model().style(id).ok_or(Fault::OBJECT)?;
                vec![style.text.over(&self.model().style_base.text)]
            }
            FontOwner::Sought(place) => {
                vec![applied(
                    TextFormat::default(),
                    &place.0.search.borrow().look,
                )]
            }
            FontOwner::Replacement(place) => {
                let own = place.0.search.borrow();
                vec![applied(TextFormat::default(), &own.new_look)]
            }
        })
    }

    pub(super) fn of_font(
        &mut self,
        owner: &FontOwner,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let all = self.formats(owner)?;
        Ok(match member {
            "bold" => flag(common(&all, |own| own.bold.unwrap_or(false))),
            "italic" => flag(common(&all, |own| own.italic.unwrap_or(false))),
            "strikethrough" => flag(common(&all, |own| own.strike.unwrap_or(false))),
            "underline" => mixed(
                common(&all, |own| own.underline.unwrap_or(false))
                    .map(|own| Value::Long(i32::from(own))),
            ),
            // Без указания в файле Word берёт 10 пт.
            "size" => mixed(
                common(&all, |own| own.half_points.unwrap_or(20))
                    .map(|own| Value::Single(f32::from(own) / 2.0)),
            ),
            "" | "name" | "nameascii" | "nameother" => {
                let name = common(&all, |own| own.font.clone()).flatten();
                Value::from(name.unwrap_or_default().as_str())
            }
            "color" => mixed(common(&all, |own| own.color).map(|own| match own {
                Some(own) => color::to_value(own),
                None => Value::Long(AUTOMATIC as i32),
            })),
            "colorindex" => mixed(common(&all, |own| own.color).map(|own| {
                let known = own.and_then(|own| PALETTE.iter().position(|one| *one == own));
                Value::count(known.map_or(0, |at| at + 1))
            })),
            "allcaps"
            | "smallcaps"
            | "hidden"
            | "superscript"
            | "subscript"
            | "doublestrikethrough"
            | "shadow"
            | "outline"
            | "emboss"
            | "engrave" => Value::Long(0),
            "duplicate" => Thing::Font(owner.clone()).value(),
            "reset" => {
                match owner {
                    FontOwner::Text(place) => self.plain_look(place)?,
                    _ => return Err(self.unsupported(EFFECTS)),
                }
                Value::Empty
            }
            "grow" | "shrink" => {
                let size = common(&all, |own| own.half_points.unwrap_or(20)).unwrap_or(20);
                let size = match member {
                    "grow" => size.saturating_add(2),
                    _ => size.saturating_sub(2).max(2),
                };
                self.apply_look(owner, FormatChange::HalfPoints(size))?;
                Value::Empty
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    /// Возвращает тексту вид его стиля.
    fn plain_look(&mut self, place: &Place) -> Result<(), Fault> {
        let span = place.span();
        if span.is_caret() {
            if *place == self.chosen {
                self.typing.clear();
            }
            return Ok(());
        }
        self.restyle(span, |own| {
            *own = TextFormat {
                revision: own.revision.take(),
                link: own.link.take(),
                comments: std::mem::take(&mut own.comments),
                bookmarks: std::mem::take(&mut own.bookmarks),
                control: own.control.take(),
                ..TextFormat::default()
            };
        })
    }

    fn switched(&self, owner: &FontOwner, member: &str, value: &Value) -> Result<bool, Fault> {
        match value.whole()? {
            0 => Ok(false),
            TOGGLE => {
                let all = self.formats(owner)?;
                let own = common(&all, |own| match member {
                    "bold" => own.bold,
                    "italic" => own.italic,
                    _ => own.strike,
                });
                Ok(!own.flatten().unwrap_or(false))
            }
            own if own == i64::from(MIXED) => Err(Fault::ARGUMENT),
            _ => Ok(true),
        }
    }

    pub(super) fn set_font(
        &mut self,
        owner: &FontOwner,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let change = match member {
            // Шрифт целиком: `Font = other.Font`.
            "" => {
                let Some(Thing::Font(from)) = value.foreign::<Thing>() else {
                    return Err(Fault::TYPE);
                };
                let own = self.formats(&from.clone())?;
                for change in own.first().map(carried).unwrap_or_default() {
                    self.apply_look(owner, change)?;
                }
                return Ok(());
            }
            "bold" => FormatChange::Bold(self.switched(owner, member, value)?),
            "italic" => FormatChange::Italic(self.switched(owner, member, value)?),
            "strikethrough" => FormatChange::Strike(self.switched(owner, member, value)?),
            "underline" => FormatChange::Underline(match value.whole()? {
                0 => false,
                1 => true,
                _ => return Err(self.unsupported(LINES)),
            }),
            "size" => {
                let size = self.number(value)?;
                if !(1.0..=1638.0).contains(&size) {
                    return Err(Fault::ARGUMENT);
                }
                FormatChange::HalfPoints((size * 2.0).round() as u16)
            }
            "name" | "nameascii" | "nameother" => FormatChange::Font(self.text(value)?),
            "color" | "colorindex" => {
                let own = value.whole()?;
                let is_automatic = own == AUTOMATIC || (member == "colorindex" && own == 0);
                if is_automatic {
                    if let FontOwner::Text(place) = owner {
                        return self.restyle(place.span(), |own| own.color = None);
                    }
                    FormatChange::Color([0; 3])
                } else if member == "color" {
                    FormatChange::Color(color::from_value(value)?)
                } else {
                    let at = usize::try_from(own - 1).map_err(|_| Fault::ARGUMENT)?;
                    FormatChange::Color(*PALETTE.get(at).ok_or(Fault::ARGUMENT)?)
                }
            }
            "allcaps"
            | "smallcaps"
            | "hidden"
            | "superscript"
            | "subscript"
            | "doublestrikethrough"
            | "shadow"
            | "outline"
            | "emboss"
            | "engrave"
            | "spacing"
            | "scaling"
            | "position"
            | "kerning"
            | "underlinecolor"
            | "animation" => {
                // Выключить то, чего и так нет, можно.
                let own = self.number(value)?;
                let is_off = own == 0.0 || (member == "scaling" && own == 100.0);
                return match is_off || member == "underlinecolor" && value.whole()? == AUTOMATIC {
                    true => Ok(()),
                    false => Err(self.unsupported(EFFECTS)),
                };
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.apply_look(owner, change)
    }

    fn apply_look(&mut self, owner: &FontOwner, change: FormatChange) -> Result<(), Fault> {
        match owner {
            FontOwner::Text(place) => {
                let span = place.span();
                if span.is_caret() {
                    // Без выделения меняется только то, что напечатают дальше.
                    if *place == self.chosen {
                        Search::put(&mut self.typing, change);
                    }
                    return Ok(());
                }
                let edit = self.model().set_format(&selection(span), change);
                self.commit(edit)
            }
            FontOwner::Style(id) => {
                let edit = self.model().change_style(id, &[StyleChange::Text(change)]);
                self.commit(edit)
            }
            FontOwner::Sought(place) => {
                let mut own = place.0.search.borrow_mut();
                Search::put(&mut own.look, change);
                Ok(())
            }
            FontOwner::Replacement(place) => {
                let mut own = place.0.search.borrow_mut();
                Search::put(&mut own.new_look, change);
                Ok(())
            }
        }
    }
}
